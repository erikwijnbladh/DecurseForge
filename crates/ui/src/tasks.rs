use crate::App;
use anyhow::{Context, Result, ensure};
use eframe::egui;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime};
use wowforge_core::providers::{Download, Offer, Providers};
use wowforge_core::{self as core, Addon, Game};

pub enum Event {
    Library(Vec<Addon>, usize),
    Updates(BTreeMap<String, Offer>, Vec<String>),
    Results(Vec<Offer>),
    Resolved(Offer),
    Installed(Addon),
    Bulk(Vec<Addon>, BTreeMap<String, Offer>, Vec<String>),
    Games(Vec<Game>),
    Zip(PathBuf),
    Notice(String),
    Failed(String),
    Canceled,
}

impl App {
    pub fn spawn(
        &mut self,
        ctx: &egui::Context,
        message: &str,
        task: impl FnOnce() -> Result<Event> + Send + 'static,
    ) {
        if self.busy || self.demo {
            return;
        }
        self.busy = true;
        self.notice = message.into();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let event = task().unwrap_or_else(|error| Event::Failed(format!("{error:#}")));
            if tx.send(event).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub fn take_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            self.busy = false;
            match event {
                Event::Library(addons, imported) => {
                    self.addons = addons;
                    if imported > 0 {
                        self.notice = format!("Imported {imported} addons from CurseForge");
                        self.status = format!("{imported} imported from CurseForge");
                    } else {
                        self.notice.clear();
                    }
                }
                Event::Updates(updates, errors) => {
                    self.updates = updates;
                    self.notice = errors.first().map_or_else(
                        || format!("{} updates available", self.updates.len()),
                        |error| format!("{} checks failed · {error}", errors.len()),
                    );
                }
                Event::Results(results) => {
                    self.selected_addon = results
                        .first()
                        .map(|offer| offer.addon.id.clone())
                        .unwrap_or_default();
                    self.results = results;
                    self.notice.clear();
                }
                Event::Resolved(offer) => {
                    let id = &offer.addon.id;
                    if let Some(result) = self.results.iter_mut().find(|row| row.addon.id == *id) {
                        *result = offer.clone();
                    }
                    if let Some(result) = self.updates.get_mut(id) {
                        *result = offer.clone();
                    }
                    self.resolved.insert(offer.addon.id.clone(), offer);
                    self.notice.clear();
                }
                Event::Installed(addon) => {
                    self.notice = format!("Installed {} {}", addon.name, addon.version);
                    self.selected_addon = addon.id.clone();
                    self.updates.remove(&addon.id);
                    self.addons.retain(|row| row.id != addon.id);
                    self.addons.push(addon);
                    self.addons.sort_by_key(|row| row.name.to_lowercase());
                }
                Event::Bulk(addons, remaining, errors) => {
                    self.addons = addons;
                    self.updates = remaining;
                    self.notice = errors
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Direct updates installed".into());
                }
                Event::Games(games) => {
                    self.settings.add_games(games);
                    if let Err(error) = self.settings.save() {
                        self.notice = error.to_string();
                    } else {
                        self.reload = true;
                    }
                }
                Event::Zip(path) => {
                    self.pending_zip = Some(path);
                    self.notice.clear();
                }
                Event::Notice(message) | Event::Failed(message) => self.notice = message,
                Event::Canceled => self.notice.clear(),
            }
        }
        self.icons.drain();
    }

    pub fn read_library(&mut self, ctx: &egui::Context) {
        self.reload = false;
        self.updates.clear();
        self.results.clear();
        self.resolved.clear();
        self.selected_addon.clear();
        self.addons.clear();
        let Some(game) = self.game() else { return };
        self.spawn(ctx, "Reading installed addons…", move || {
            let mut addons = core::library(&game)?;
            let mut imported = 0;
            if addons.is_empty() {
                for file in ["AddonGameInstance.json", "AddOnGameInstance.json"] {
                    for directory in [
                        game.path.clone(),
                        game.path.join("Interface"),
                        game.path.join("Interface/AddOns"),
                    ] {
                        let path = directory.join(file);
                        if path.is_file() {
                            imported = core::import_curseforge(&game, &path)?;
                            addons = core::library(&game)?;
                            break;
                        }
                    }
                    if !addons.is_empty() {
                        break;
                    }
                }
            }
            addons.sort_by_key(|row| row.name.to_lowercase());
            Ok(Event::Library(addons, imported))
        });
    }

    pub fn check(&mut self, ctx: &egui::Context) {
        let Some(game) = self.game() else { return };
        let addons = self.addons.clone();
        let key = self.key.clone();
        self.spawn(ctx, "Checking for updates…", move || {
            let client = Providers::new(&key)?;
            let mut updates = BTreeMap::new();
            let mut errors = Vec::new();
            for addon in addons {
                match client.update(&addon, game.flavor) {
                    Ok(Some(offer)) if offer.newer_than(&addon) => {
                        updates.insert(addon.id, offer);
                    }
                    Ok(_) => {}
                    Err(error) => errors.push(format!("{} · {error}", addon.name)),
                }
            }
            Ok(Event::Updates(updates, errors))
        });
    }

    pub fn search(&mut self, ctx: &egui::Context) {
        if self.demo {
            self.results = self
                .demo_results
                .iter()
                .filter(|offer| {
                    offer
                        .addon
                        .name
                        .to_lowercase()
                        .contains(&self.query.to_lowercase())
                })
                .cloned()
                .collect();
            self.selected_addon = self
                .results
                .first()
                .map(|offer| offer.addon.id.clone())
                .unwrap_or_default();
            return;
        }
        let Some(game) = self.game() else { return };
        let query = self.query.clone();
        let source = self.source.to_owned();
        let key = self.key.clone();
        self.spawn(ctx, "Searching catalog…", move || {
            Ok(Event::Results(Providers::new(&key)?.search(
                query.trim(),
                &source,
                game.flavor,
            )?))
        });
    }

    pub fn resolve(&mut self, ctx: &egui::Context, offer: Offer) {
        let Some(game) = self.game() else { return };
        let key = self.key.clone();
        self.spawn(ctx, "Looking for an alternate download…", move || {
            Ok(Event::Resolved(
                Providers::new(&key)?.resolve(offer, game.flavor),
            ))
        });
    }

    pub fn fetch(&mut self, ctx: &egui::Context, offer: Offer) {
        let Some(game) = self.game() else { return };
        let key = self.key.clone();
        self.spawn(ctx, "Downloading and installing…", move || {
            let client = Providers::new(&key)?;
            let archive = client.fetch_archive(&offer, &std::env::temp_dir())?;
            Ok(Event::Installed(core::install(
                &game,
                archive.path(),
                offer.addon,
            )?))
        });
    }

    pub fn install_selected_zip(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        offer: Option<Offer>,
    ) {
        let Some(game) = self.game() else { return };
        let addon = offer.map(|offer| offer.addon).unwrap_or_else(|| Addon {
            id: String::new(),
            name: String::new(),
            version: String::new(),
            source: core::Source::Local,
            artifact: String::new(),
            folders: vec![],
            icon: String::new(),
        });
        self.spawn(ctx, "Verifying and installing ZIP…", move || {
            Ok(Event::Installed(core::install(&game, &path, addon)?))
        });
    }

    pub fn open_download(&mut self, offer: Offer) {
        if self.demo {
            self.notice =
                "Browser download preview · choose a ZIP to continue in the live app".into();
            return;
        }
        if let Download::Browser { url, filename } = &offer.download {
            let watch = core::downloads_dir().map(|dir| Watch::new(dir, filename, offer.clone()));
            match open::that_detached(url) {
                Ok(()) => self.watch = watch,
                Err(error) => self.notice = error.to_string(),
            }
        }
    }

    pub fn choose_root(&mut self, ctx: &egui::Context) {
        self.spawn(ctx, "Choose your World of Warcraft folder…", || {
            let Some(root) = rfd::FileDialog::new()
                .set_title("Select WoW folder")
                .pick_folder()
            else {
                return Ok(Event::Canceled);
            };
            let games = core::detect(&root);
            ensure!(
                !games.is_empty(),
                "No WoW installation folders found in {}",
                root.display()
            );
            Ok(Event::Games(games))
        });
    }

    pub fn choose_zip(&mut self, ctx: &egui::Context) {
        self.spawn(ctx, "Choose an addon ZIP…", || {
            Ok(rfd::FileDialog::new()
                .add_filter("Addon ZIP", &["zip"])
                .pick_file()
                .map_or(Event::Canceled, Event::Zip))
        });
    }

    pub fn backup(&mut self, ctx: &egui::Context) {
        let Some(game) = self.game() else { return };
        self.spawn(ctx, "Backing up WTF…", move || {
            let path = core::backup(&game, &core::config_dir()?.join("backups"))?;
            Ok(Event::Notice(format!("Backup saved · {}", path.display())))
        });
    }

    pub fn import(&mut self, ctx: &egui::Context) {
        let Some(game) = self.game() else { return };
        self.spawn(ctx, "Choose AddonGameInstance.json…", move || {
            let Some(file) = rfd::FileDialog::new()
                .add_filter("CurseForge file", &["json"])
                .set_directory(&game.path)
                .pick_file()
            else {
                return Ok(Event::Canceled);
            };
            let count = core::import_curseforge(&game, &file)?;
            let mut addons = core::library(&game)?;
            addons.sort_by_key(|row| row.name.to_lowercase());
            Ok(Event::Library(addons, count))
        });
    }
}

pub struct Watch {
    dir: PathBuf,
    filename: String,
    baseline: HashMap<PathBuf, (u64, SystemTime)>,
    pending: Option<(PathBuf, u64, SystemTime)>,
    pub offer: Offer,
    pub detected: Option<PathBuf>,
}

impl Watch {
    fn new(dir: PathBuf, filename: &str, offer: Offer) -> Self {
        Self {
            baseline: zip_stats(&dir).into_iter().collect(),
            dir,
            filename: filename.to_owned(),
            pending: None,
            offer,
            detected: None,
        }
    }

    pub fn poll(&mut self) {
        if self.detected.is_some() {
            return;
        }
        let Some(stem) = Path::new(&self.filename)
            .file_stem()
            .and_then(|part| part.to_str())
        else {
            return;
        };
        let candidate = zip_stats(&self.dir)
            .into_iter()
            .filter(|(path, meta)| self.baseline.get(path) != Some(meta) && meta.0 > 0)
            .filter(|(path, _)| {
                path.file_stem()
                    .and_then(|part| part.to_str())
                    .is_some_and(|s| {
                        s == stem
                            || s.strip_prefix(stem)
                                .and_then(|suffix| suffix.strip_prefix(" ("))
                                .and_then(|suffix| suffix.strip_suffix(')'))
                                .is_some_and(|suffix| suffix.parse::<u32>().is_ok())
                    })
            })
            .max_by_key(|(_, (_, modified))| *modified)
            .map(|(path, (len, modified))| (path, len, modified));
        if let Some((path, _, _)) = candidate.as_ref().filter(|_| candidate == self.pending) {
            self.detected = Some(path.clone());
        }
        self.pending = candidate;
    }
}

fn zip_stats(dir: &Path) -> Vec<(PathBuf, (u64, SystemTime))> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let row = row.ok()?;
            let path = row.path();
            if !path.extension()?.eq_ignore_ascii_case("zip") || !row.file_type().ok()?.is_file() {
                return None;
            }
            let metadata = row.metadata().ok()?;
            Some((path, (metadata.len(), metadata.modified().ok()?)))
        })
        .collect()
}

type IconResult = (String, Option<egui::ColorImage>);

pub struct Icons {
    tx: Sender<(String, egui::Context)>,
    rx: Receiver<IconResult>,
    pending: std::collections::HashSet<String>,
    textures: HashMap<String, egui::TextureHandle>,
    ctx: egui::Context,
}

impl Icons {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, queue) = mpsc::channel::<(String, egui::Context)>();
        let (results, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok(client) = Providers::new("") else {
                return;
            };
            while let Ok((url, ctx)) = queue.recv() {
                let icon = (|| -> Result<egui::ColorImage> {
                    let bytes = client.icon(&url)?;
                    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                        .with_guessed_format()?;
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(1024);
                    limits.max_image_height = Some(1024);
                    reader.limits(limits);
                    let image = reader.decode()?.thumbnail(72, 72).to_rgba8();
                    Ok(egui::ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        image.as_raw(),
                    ))
                })()
                .ok();
                if results.send((url, icon)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self {
            tx,
            rx,
            pending: Default::default(),
            textures: Default::default(),
            ctx: ctx.clone(),
        }
    }

    pub fn drain(&mut self) {
        for (url, icon) in self.rx.try_iter() {
            if let Some(icon) = icon {
                let handle = self
                    .ctx
                    .load_texture(&url, icon, egui::TextureOptions::LINEAR);
                self.textures.insert(url, handle);
            }
        }
    }

    pub fn get(&mut self, url: &str) -> Option<egui::TextureId> {
        if url.is_empty() {
            return None;
        }
        if self.pending.insert(url.to_owned()) {
            let _ = self.tx.send((url.to_owned(), self.ctx.clone()));
        }
        self.textures.get(url).map(egui::TextureHandle::id)
    }
}

pub fn find_dropped(ctx: &egui::Context) -> Option<PathBuf> {
    ctx.input(|input| {
        input
            .raw
            .dropped_files
            .iter()
            .filter_map(|file| file.path.as_ref())
            .find(|path| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
            })
            .cloned()
    })
}

pub fn check_watch(app: &mut App, ctx: &egui::Context) {
    if let Some(watch) = &mut app.watch {
        watch.poll();
        if watch.detected.is_none() {
            ctx.request_repaint_after(Duration::from_secs(3));
        }
    }
}

pub fn environment_key() -> String {
    std::env::var("CURSEFORGE_API_KEY").unwrap_or_default()
}

pub fn bulk_install(game: &Game, key: &str, offers: &[Offer]) -> Result<(Vec<Addon>, Vec<String>)> {
    let client = Providers::new(key)?;
    let mut errors = vec![];
    for offer in offers {
        let attempt = || -> Result<()> {
            let file = client.fetch_archive(offer, &std::env::temp_dir())?;
            core::install(game, file.path(), offer.addon.clone())?;
            Ok(())
        };
        if let Err(error) = attempt() {
            errors.push(format!("{} · {error}", offer.addon.name));
        }
    }
    Ok((
        core::library(game).context("Reloading library after updates")?,
        errors,
    ))
}
