use crate::{Addon, Flavor, Source};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Url, blocking::Client, header::HeaderValue};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, Read};
use std::path::Path;
use std::time::Duration;
use tempfile::NamedTempFile;

const CURSE: &str = "https://api.curseforge.com/v1";
const WOWI: &str = "https://api.mmoui.com/v3/game/WOW";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Download {
    Direct(String),
    Alternate { provider: String, url: String },
    Browser { url: String, filename: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Offer {
    pub addon: Addon,
    pub author: String,
    pub summary: String,
    pub page: String,
    pub download: Download,
}

impl Offer {
    pub fn provider(&self) -> &str {
        match &self.download {
            Download::Alternate { provider, .. } => provider,
            _ => self.addon.source.name(),
        }
    }

    pub fn newer_than(&self, installed: &Addon) -> bool {
        if self.addon.version == installed.version || self.addon.artifact == installed.artifact {
            return false;
        }
        match (
            self.addon.artifact.parse::<u64>(),
            installed.artifact.parse::<u64>(),
        ) {
            (Ok(available), Ok(current)) => available > current,
            _ => true,
        }
    }
}

pub struct Providers {
    http: Client,
    curse: Client,
    key: Option<HeaderValue>,
}

impl Providers {
    pub fn new(key: &str) -> Result<Self> {
        fn client() -> reqwest::blocking::ClientBuilder {
            Client::builder()
                .https_only(true)
                .user_agent(concat!("DecurseForge/", env!("CARGO_PKG_VERSION")))
                .timeout(Duration::from_secs(30))
                .connect_timeout(Duration::from_secs(8))
        }
        let mut key = (!key.trim().is_empty())
            .then(|| HeaderValue::from_str(key.trim()))
            .transpose()?;
        if let Some(key) = &mut key {
            key.set_sensitive(true);
        }
        Ok(Self {
            http: client().build()?,
            curse: client()
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            key,
        })
    }

    fn json<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        let response = self.http.get(url).send()?.error_for_status()?;
        Ok(serde_json::from_reader(response.take(16 * 1024 * 1024))?)
    }

    fn cf<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T> {
        let key = self
            .key
            .as_ref()
            .context("Add your CurseForge API key in Settings")?;
        let response = self
            .curse
            .get(format!("{CURSE}/{path}"))
            .header("x-api-key", key)
            .query(query)
            .send()?
            .error_for_status()?;
        Ok(serde_json::from_reader::<_, Envelope<T>>(response.take(16 * 1024 * 1024))?.data)
    }

    pub fn search(&self, query: &str, provider: &str, flavor: Flavor) -> Result<Vec<Offer>> {
        match provider {
            "CurseForge" => {
                let mut params = vec![
                    ("gameId", "1"),
                    ("classId", "1"),
                    ("pageSize", "30"),
                    ("searchFilter", query),
                ];
                if let Some(kind) = game_version_type(flavor) {
                    params.push(("gameVersionTypeId", kind));
                }
                let mods: Vec<CurseMod> = self.cf("mods/search", &params)?;
                let mut offers = Vec::new();
                for project in mods {
                    if let Some(file) = choose_file(&project.latest_files, flavor) {
                        offers.push(curse_offer(&project, file));
                    } else if let Some(index) = project
                        .latest_files_indexes
                        .iter()
                        .filter(|file| {
                            file.release_type == 1 && compatible(&file.game_version, flavor)
                        })
                        .max_by_key(|file| file.file_id)
                        && let Ok(file) = self.cf::<CurseFile>(
                            &format!("mods/{}/files/{}", project.id, index.file_id),
                            &[],
                        )
                    {
                        offers.push(curse_offer(&project, &file));
                    }
                }
                Ok(offers)
            }
            "GitHub" => Ok(vec![self.github(query.trim(), flavor)?]),
            "WoWInterface" => {
                let list: Vec<Wowi> = self.json(&format!("{WOWI}/filelist.json"))?;
                let search = query.to_lowercase();
                let mut offers = Vec::new();
                for row in list
                    .into_iter()
                    .filter(|row| row.name.to_lowercase().contains(&search))
                    .take(15)
                {
                    offers.push(row.offer()?);
                }
                Ok(offers)
            }
            "Tukui" => Ok(self
                .tukui()?
                .into_iter()
                .filter(|addon| addon.name.to_lowercase().contains(&query.to_lowercase()))
                .filter(|addon| {
                    addon
                        .patch
                        .iter()
                        .any(|version| compatible(version, flavor))
                })
                .map(Tukui::offer)
                .collect()),
            _ => bail!("Unknown provider"),
        }
    }

    pub fn update(&self, addon: &Addon, flavor: Flavor) -> Result<Option<Offer>> {
        match &addon.source {
            Source::CurseForge(id) => {
                let project: CurseMod = self.cf(&format!("mods/{id}"), &[])?;
                let params = game_version_type(flavor)
                    .map(|kind| vec![("gameVersionTypeId", kind), ("pageSize", "50")])
                    .unwrap_or_else(|| vec![("pageSize", "50")]);
                let files: Vec<CurseFile> = self.cf(&format!("mods/{id}/files"), &params)?;
                let Some(file) = choose_file(&files, flavor) else {
                    return Ok(None);
                };
                Ok(Some(self.resolve(curse_offer(&project, file), flavor)))
            }
            Source::GitHub(repo) => self.github(repo, flavor).map(Some),
            Source::WoWInterface(id) => self.wowi(*id).map(Some),
            Source::Tukui(slug) => Ok(self
                .tukui()?
                .into_iter()
                .find(|row| {
                    &row.slug == slug && row.patch.iter().any(|version| compatible(version, flavor))
                })
                .map(Tukui::offer)),
            Source::Local => Ok(None),
        }
    }

    pub fn resolve(&self, mut offer: Offer, flavor: Flavor) -> Offer {
        if !matches!(offer.download, Download::Browser { .. }) {
            return offer;
        }
        let Source::CurseForge(id) = offer.addon.source else {
            return offer;
        };
        let Ok(project) = self.cf::<CurseMod>(&format!("mods/{id}"), &[]) else {
            return offer;
        };
        if let Some(repo) = repository(&project.links.source_url)
            .ok()
            .or_else(|| alternate_github(id).map(str::to_owned))
            && let Ok(fallback) = self.github(&repo, flavor)
            && matching_release(&offer.addon.version, &fallback.addon.version)
            && let Download::Direct(url) = fallback.download
        {
            offer.download = Download::Alternate {
                provider: "GitHub".into(),
                url,
            };
            return offer;
        }
        if let Ok(rows) = self.json::<Vec<Wowi>>(&format!("{WOWI}/filelist.json")) {
            let name = normalized(&project.name);
            let mut candidates = rows.into_iter().filter(|row| {
                normalized(&row.name) == name
                    && project
                        .authors
                        .iter()
                        .any(|author| normalized(&author.name) == normalized(&row.author))
            });
            if let Some(row) = candidates.next().filter(|_| candidates.next().is_none())
                && let Ok(fallback) = self.wowi(row.id.parse().unwrap_or_default())
                && matching_release(&offer.addon.version, &fallback.addon.version)
                && let Download::Direct(url) = fallback.download
            {
                offer.download = Download::Alternate {
                    provider: "WoWInterface".into(),
                    url,
                };
            }
        }
        offer
    }

    pub fn wowi(&self, id: u64) -> Result<Offer> {
        let rows: Vec<Wowi> = self.json(&format!("{WOWI}/filedetails/{id}.json"))?;
        rows.into_iter()
            .next()
            .context("WoWInterface project not found")?
            .offer()
    }

    fn tukui(&self) -> Result<Vec<Tukui>> {
        self.json("https://api.tukui.org/v1/addons")
    }

    pub fn github(&self, repository: &str, flavor: Flavor) -> Result<Offer> {
        let repo = self::repository(repository)?;
        ensure!(
            !matches!(
                flavor,
                Flavor::Ptr | Flavor::Beta | Flavor::ClassicPtr | Flavor::ClassicBeta
            ),
            "Use an explicitly compatible ZIP for test realms"
        );
        let releases: Vec<Release> = self.json(&format!(
            "https://api.github.com/repos/{repo}/releases?per_page=10"
        ))?;
        for release in releases.into_iter().filter(|r| !r.draft && !r.prerelease) {
            let manifest = release
                .assets
                .iter()
                .find(|asset| asset.name == "release.json")
                .map(|asset| self.json::<ReleaseManifest>(&asset.browser_download_url));
            let exact = || {
                release
                    .assets
                    .iter()
                    .find(|asset| tagged_for(&asset.name, flavor))
            };
            let asset = match manifest {
                Some(Ok(manifest)) => release.assets.iter().find(|asset| {
                    manifest.releases.iter().any(|file| {
                        file.filename == asset.name
                            && !file.nolib
                            && file.metadata.iter().any(|patch| patch.matches(flavor))
                    })
                }),
                Some(Err(_)) => exact(),
                None => exact().or_else(|| {
                    let mut generic = release.assets.iter().filter(|asset| {
                        let name = asset.name.to_ascii_lowercase();
                        name.ends_with(".zip")
                            && !name.contains("nolib")
                            && !Flavor::ALL
                                .into_iter()
                                .any(|flavor| tagged_for(&name, flavor))
                    });
                    let first = generic.next();
                    first.filter(|_| flavor == Flavor::Retail && generic.next().is_none())
                }),
            };
            if let Some(asset) = asset {
                let (owner, name) = repo.split_once('/').context("Invalid repository")?;
                return Ok(Offer {
                    addon: Addon {
                        id: format!("gh:{}", repo.to_ascii_lowercase()),
                        name: name.into(),
                        version: release.tag_name,
                        artifact: asset.id.to_string(),
                        source: Source::GitHub(repo.clone()),
                        folders: vec![],
                        icon: String::new(),
                    },
                    author: owner.into(),
                    summary: String::new(),
                    page: release.html_url,
                    download: Download::Direct(asset.browser_download_url.clone()),
                });
            }
        }
        bail!(
            "No matching addon ZIP in recent GitHub releases for {}",
            flavor.name()
        )
    }

    pub fn fetch_archive(&self, offer: &Offer, destination: &Path) -> Result<NamedTempFile> {
        let resolved;
        let url = match &offer.download {
            Download::Direct(url) if url.is_empty() => {
                let Source::WoWInterface(id) = offer.addon.source else {
                    bail!("Missing download URL")
                };
                resolved = self.wowi(id)?;
                let Download::Direct(url) = &resolved.download else {
                    bail!("Missing download URL")
                };
                ensure!(!url.is_empty(), "Missing WoWInterface download URL");
                url
            }
            Download::Direct(url) | Download::Alternate { url, .. } => url,
            Download::Browser { .. } => bail!("This author requires a browser download"),
        };
        let response = self.http.get(url).send()?.error_for_status()?;
        let limit = 512 * 1024 * 1024;
        ensure!(
            response.content_length().unwrap_or_default() <= limit,
            "Download exceeds 512 MiB"
        );
        let mut output = NamedTempFile::new_in(destination)?;
        ensure!(
            io::copy(&mut response.take(limit + 1), &mut output)? <= limit,
            "Download exceeds 512 MiB"
        );
        Ok(output)
    }

    pub fn icon(&self, url: &str) -> Result<Vec<u8>> {
        let response = self
            .http
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()?
            .error_for_status()?;
        let mut bytes = vec![];
        response.take(1024 * 1024).read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

fn choose_file(files: &[CurseFile], flavor: Flavor) -> Option<&CurseFile> {
    files
        .iter()
        .filter(|file| {
            file.release_type == 1
                && file
                    .game_versions
                    .iter()
                    .any(|version| compatible(version, flavor))
        })
        .max_by(|a, b| (&a.file_date, a.id).cmp(&(&b.file_date, b.id)))
}

fn curse_offer(project: &CurseMod, file: &CurseFile) -> Offer {
    let page = project.links.website_url.clone();
    let direct = if project.allow_mod_distribution == Some(false) {
        None
    } else {
        file.download_url.clone().filter(|url| !url.is_empty())
    };
    let download = match direct {
        Some(url) => Download::Direct(url),
        None => Download::Browser {
            url: format!("{}/download/{}", page.trim_end_matches('/'), file.id),
            filename: file.file_name.clone(),
        },
    };
    Offer {
        addon: Addon {
            id: format!("cf:{}", project.id),
            name: project.name.clone(),
            version: file.display_name.clone(),
            artifact: file.id.to_string(),
            source: Source::CurseForge(project.id),
            folders: vec![],
            icon: project
                .logo
                .as_ref()
                .map(|logo| logo.thumbnail_url.clone())
                .unwrap_or_default(),
        },
        author: project
            .authors
            .first()
            .map(|author| author.name.clone())
            .unwrap_or_default(),
        summary: project.summary.clone(),
        page,
        download,
    }
}

fn game_version_type(flavor: Flavor) -> Option<&'static str> {
    match flavor {
        Flavor::Retail => Some("517"),
        Flavor::Forever => Some("88568"),
        Flavor::Era => Some("67408"),
        Flavor::Anniversary => Some("73246"),
        Flavor::Classic => Some("79434"),
        _ => None,
    }
}

fn compatible(version: &str, flavor: Flavor) -> bool {
    let version = version.to_ascii_lowercase();
    let next = version.contains("ptr") || version.contains("beta");
    let major = version
        .split('.')
        .next()
        .and_then(|part| part.parse::<u32>().ok())
        .unwrap_or(0);
    match flavor {
        Flavor::Retail => major >= 10 && !next,
        Flavor::Forever => version.starts_with("1.60.") && !next,
        Flavor::Era => (version.starts_with("1.14.") || version.starts_with("1.15.")) && !next,
        Flavor::Classic => (3..=9).contains(&major) && !next,
        Flavor::Anniversary => version.starts_with("2.5.") && !next,
        Flavor::Ptr => version.contains("ptr") && major >= 10,
        Flavor::Beta => version.contains("beta") && major >= 10,
        Flavor::ClassicPtr => version.contains("ptr") && major < 10,
        Flavor::ClassicBeta => version.contains("beta") && major < 10,
    }
}

fn tagged_for(name: &str, flavor: Flavor) -> bool {
    let suffix: &[&str] = match flavor {
        Flavor::Retail => &["retail", "mainline"],
        Flavor::Forever => &["forever"],
        Flavor::Classic => &["mists", "mop", "cata", "wrath"],
        Flavor::Era => &["vanilla", "classic", "era", "classic-era"],
        Flavor::Anniversary => &["anniversary", "tbc", "bcc"],
        _ => &[],
    };
    let name = name.to_ascii_lowercase();
    !name.contains("nolib")
        && suffix
            .iter()
            .any(|tag| name.ends_with(&format!("-{tag}.zip")))
}

fn repository(input: &str) -> Result<String> {
    let value = if input.starts_with("https://") {
        let url = Url::parse(input)?;
        ensure!(
            url.host_str() == Some("github.com"),
            "Enter a github.com repository URL"
        );
        let parts: Vec<_> = url.path().trim_matches('/').split('/').take(2).collect();
        parts.join("/")
    } else {
        input.to_owned()
    };
    let value = value.strip_suffix(".git").unwrap_or(&value);
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    };
    ensure!(
        value
            .split_once('/')
            .is_some_and(|(owner, name)| valid(owner) && valid(name)),
        "Enter a GitHub repository such as WeakAuras/WeakAuras2"
    );
    Ok(value.to_owned())
}

fn normalized(input: &str) -> String {
    input
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn matching_release(curse: &str, alternate: &str) -> bool {
    let version = |value: &str| {
        value
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .to_ascii_lowercase()
    };
    let alternate = version(alternate);
    !alternate.is_empty() && version(curse) == alternate
}

fn alternate_github(id: u64) -> Option<&'static str> {
    match id {
        6124 => Some("Auctionator/Auctionator"),
        61284 => Some("Tercioo/Details-Damage-Meter"),
        3358 => Some("DeadlyBossMods/DeadlyBossMods"),
        1592 => Some("Jaliborc/Bagnon"),
        _ => None,
    }
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurseMod {
    id: u64,
    name: String,
    summary: String,
    authors: Vec<Author>,
    logo: Option<Logo>,
    links: Links,
    allow_mod_distribution: Option<bool>,
    latest_files: Vec<CurseFile>,
    #[serde(default)]
    latest_files_indexes: Vec<FileIndex>,
}

#[derive(Deserialize)]
struct Author {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Logo {
    thumbnail_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Links {
    website_url: String,
    #[serde(default, deserialize_with = "null_string")]
    source_url: String,
}

fn null_string<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(input)?.unwrap_or_default())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileIndex {
    file_id: u64,
    game_version: String,
    release_type: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CurseFile {
    id: u64,
    display_name: String,
    file_name: String,
    release_type: u32,
    file_date: String,
    game_versions: Vec<String>,
    download_url: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    html_url: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct ReleaseManifest {
    releases: Vec<PackagedFile>,
}

#[derive(Deserialize)]
struct PackagedFile {
    filename: String,
    #[serde(default)]
    nolib: bool,
    metadata: Vec<PackagePatch>,
}

#[derive(Deserialize)]
struct PackagePatch {
    flavor: String,
    interface: u32,
}

impl PackagePatch {
    fn matches(&self, flavor: Flavor) -> bool {
        let version = format!(
            "{}.{}.{}",
            self.interface / 10_000,
            self.interface / 100 % 100,
            self.interface % 100
        );
        (!self.flavor.contains("beta") && !self.flavor.contains("ptr"))
            && compatible(&version, flavor)
    }
}

#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct Wowi {
    #[serde(rename = "UID")]
    id: String,
    #[serde(rename = "UIName")]
    name: String,
    #[serde(rename = "UIAuthorName", default)]
    author: String,
    #[serde(rename = "UIVersion")]
    version: String,
    #[serde(rename = "UIFileInfoURL", default)]
    page: String,
    #[serde(rename = "UIDownload", default)]
    url: String,
}

impl Wowi {
    fn offer(self) -> Result<Offer> {
        let id = self.id.parse()?;
        let page = if self.page.is_empty() {
            format!("https://www.wowinterface.com/downloads/info{id}.html")
        } else {
            self.page
        };
        Ok(Offer {
            addon: Addon {
                id: format!("wowi:{id}"),
                name: self.name,
                artifact: self.version.clone(),
                version: self.version,
                source: Source::WoWInterface(id),
                folders: vec![],
                icon: String::new(),
            },
            author: self.author,
            summary: String::new(),
            page,
            download: Download::Direct(self.url),
        })
    }
}

#[derive(Deserialize)]
struct Tukui {
    slug: String,
    name: String,
    author: String,
    url: String,
    version: String,
    web_url: String,
    small_desc: String,
    logo_square_url: String,
    patch: Vec<String>,
}

impl Tukui {
    fn offer(self) -> Offer {
        Offer {
            addon: Addon {
                id: format!("tukui:{}", self.slug),
                name: self.name,
                version: self.version.clone(),
                source: Source::Tukui(self.slug),
                artifact: self.version,
                folders: vec![],
                icon: self.logo_square_url,
            },
            author: self.author,
            summary: self.small_desc,
            page: self.web_url,
            download: Download::Direct(self.url),
        }
    }
}
