use crate::{Addon, Game, read_json, write_json};
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use walkdir::WalkDir;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Default, Deserialize, Serialize)]
struct Registry {
    revision: u64,
    addons: Vec<Addon>,
}

#[derive(Deserialize, Serialize)]
struct Journal {
    revision: u64,
    old: Vec<String>,
    new: Vec<String>,
}

struct Library {
    _lock: File,
    dir: PathBuf,
    addons: PathBuf,
    registry: Registry,
}

impl Library {
    fn open(game: &Game) -> Result<Self> {
        require_directory(&game.path)?;
        let dir = ensure_directory(&game.path.join(".decurseforge"))?;
        let addons =
            ensure_directory(&ensure_directory(&game.path.join("Interface"))?.join("AddOns"))?;
        let lock_path = dir.join("lock");
        if let Some(metadata) = metadata(&lock_path)? {
            ensure!(
                metadata.is_file() && !is_link(&metadata),
                "Unsafe library lock"
            );
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        FileExt::lock_exclusive(&lock)?;
        let registry: Registry = read_json(&dir.join("library.json"))?;
        for addon in &registry.addons {
            for name in &addon.folders {
                folder_name(name)?;
            }
        }
        let library = Self {
            _lock: lock,
            dir,
            addons,
            registry,
        };
        library.recover()?;
        Ok(library)
    }

    fn recover(&self) -> Result<()> {
        let dir = self.dir.join("transaction");
        if metadata(&dir)?.is_none() {
            return Ok(());
        }
        require_directory(&dir)?;
        let journal: Option<Journal> = read_json(&dir.join("journal.json"))?;
        if let Some(journal) = journal.filter(|journal| journal.revision > self.registry.revision) {
            for name in journal.old.iter().chain(&journal.new) {
                folder_name(name)?;
            }
            for name in &journal.new {
                if metadata(&dir.join("new").join(name))?.is_none() {
                    let deployed = self.addons.join(name);
                    if metadata(&deployed)?.is_some() {
                        require_directory(&deployed)?;
                        fs::rename(&deployed, dir.join("new").join(name))?;
                    }
                }
            }
            for name in &journal.old {
                let previous = dir.join("old").join(name);
                if metadata(&previous)?.is_some() {
                    require_directory(&previous)?;
                    fs::rename(previous, self.addons.join(name))?;
                }
            }
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    fn commit(&mut self, addons: Vec<Addon>) -> Result<()> {
        let registry = Registry {
            revision: self
                .registry
                .revision
                .checked_add(1)
                .context("Library revision overflow")?,
            addons,
        };
        write_json(&self.dir.join("library.json"), &registry)?;
        self.registry = registry;
        Ok(())
    }
}

pub fn library(game: &Game) -> Result<Vec<Addon>> {
    Ok(Library::open(game)?.registry.addons)
}

pub fn import_entries(game: &Game, entries: Vec<Addon>) -> Result<usize> {
    let mut lib = Library::open(game)?;
    let mut addons = lib.registry.addons.clone();
    let mut allocated: BTreeSet<_> = addons
        .iter()
        .flat_map(|addon| addon.folders.iter().map(|name| name.to_ascii_lowercase()))
        .collect();
    let on_disk = existing_directories(&lib.addons)?;
    let start = addons.len();
    for mut addon in entries {
        if addons.iter().any(|entry| entry.id == addon.id) {
            continue;
        }
        addon.folders = addon
            .folders
            .iter()
            .filter(|name| folder_name(name).is_ok())
            .filter_map(|name| on_disk.get(&name.to_ascii_lowercase()))
            .filter(|name| require_directory(&lib.addons.join(name)).is_ok())
            .filter(|name| allocated.insert(name.to_ascii_lowercase()))
            .cloned()
            .collect();
        if !addon.folders.is_empty() {
            addons.push(addon);
        }
    }
    let count = addons.len() - start;
    if count > 0 {
        lib.commit(addons)?;
    }
    Ok(count)
}

pub fn install(game: &Game, archive: &Path, mut addon: Addon) -> Result<Addon> {
    let mut lib = Library::open(game)?;
    let transaction = lib.dir.join("transaction");
    let staged = ensure_directory(&ensure_directory(&transaction)?.join("new"))?;
    let rollback = ensure_directory(&transaction.join("old"))?;
    let result = (|| {
        let (folders, toc_version) = extract(archive, &staged)?;
        if addon.id.is_empty() {
            let main = folders.first().context("No addon folders")?;
            addon.id = format!("zip:{}", main.to_ascii_lowercase());
            addon.name.clone_from(main);
            addon.version = toc_version.unwrap_or_default();
        }

        let disk = existing_directories(&lib.addons)?;
        let old = lib
            .registry
            .addons
            .iter()
            .find(|entry| entry.id == addon.id);
        let old_names: BTreeSet<_> = old
            .into_iter()
            .flat_map(|entry| entry.folders.iter())
            .map(|name| name.to_ascii_lowercase())
            .collect();
        let other_names: BTreeSet<_> = lib
            .registry
            .addons
            .iter()
            .filter(|entry| entry.id != addon.id)
            .flat_map(|entry| entry.folders.iter().map(|name| name.to_ascii_lowercase()))
            .collect();
        for name in &folders {
            let key = name.to_ascii_lowercase();
            ensure!(
                !other_names.contains(&key),
                "{name} belongs to another addon"
            );
            if disk.contains_key(&key) || metadata(&lib.addons.join(name))?.is_some() {
                ensure!(
                    old_names.contains(&key),
                    "{name} already exists and is not tracked by this addon"
                );
                require_directory(&lib.addons.join(disk.get(&key).unwrap_or(name)))?;
            }
        }
        if !old_names.is_empty() {
            ensure!(
                folders
                    .iter()
                    .any(|name| old_names.contains(&name.to_ascii_lowercase())),
                "This ZIP does not contain any of the tracked addon's folders"
            );
        }
        let old_folders: Vec<_> = old_names
            .iter()
            .filter_map(|name| disk.get(name).cloned())
            .collect();
        for name in &old_folders {
            require_directory(&lib.addons.join(name))?;
        }
        let journal = Journal {
            revision: lib
                .registry
                .revision
                .checked_add(1)
                .context("Library revision overflow")?,
            old: old_folders,
            new: folders,
        };
        write_json(&transaction.join("journal.json"), &Some(&journal))?;

        for name in &journal.old {
            fs::rename(lib.addons.join(name), rollback.join(name))?;
        }
        for name in &journal.new {
            fs::rename(staged.join(name), lib.addons.join(name))?;
        }
        addon.folders = journal.new;
        let mut addons = lib.registry.addons.clone();
        addons.retain(|entry| entry.id != addon.id);
        addons.push(addon.clone());
        lib.commit(addons)?;
        Ok(addon)
    })();

    match (result, lib.recover()) {
        (Ok(addon), Ok(())) => Ok(addon),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => {
            Err(error.context("Installed addon, but could not clean up transaction"))
        }
        (Err(error), Err(recovery)) => {
            Err(error.context(format!("Rollback interrupted: {recovery:#}")))
        }
    }
}

fn extract(archive: &Path, staged: &Path) -> Result<(Vec<String>, Option<String>)> {
    ensure!(
        fs::metadata(archive)?.len() <= LIMIT,
        "ZIP is larger than 512 MiB"
    );
    let mut zip = ZipArchive::new(BufReader::new(File::open(archive)?))?;
    ensure!(zip.len() <= 20_000, "ZIP has too many entries");
    let mut files = BTreeSet::new();
    let mut folders = BTreeMap::<String, String>::new();
    let mut manifests = BTreeMap::<String, Option<String>>::new();
    let mut written = 0;
    for index in 0..zip.len() {
        let entry = zip.by_index(index)?;
        let raw = entry.name().trim_end_matches('/').to_owned();
        if raw == ".DS_Store" || raw.starts_with("__MACOSX/") || raw == "__MACOSX" {
            continue;
        }
        let parts: Vec<_> = raw.split('/').collect();
        for part in &parts {
            safe_component(part)?;
        }
        let folder = parts[0];
        folder_name(folder)?;
        let key = folder.to_ascii_lowercase();
        let spelling = folders
            .entry(key.clone())
            .or_insert_with(|| folder.to_owned());
        ensure!(spelling == folder, "ZIP contains case-colliding folders");
        ensure!(!entry.is_symlink(), "ZIP contains a symbolic link");
        let target = parts
            .iter()
            .fold(staged.to_owned(), |path, part| path.join(part));
        if entry.is_dir() {
            fs::create_dir_all(target)?;
            continue;
        }
        ensure!(parts.len() >= 2, "ZIP must contain top-level addon folders");
        ensure!(
            files.insert(raw.to_ascii_lowercase()),
            "ZIP contains duplicate files"
        );
        ensure!(
            entry.size() <= LIMIT - written,
            "Unpacked ZIP exceeds 512 MiB"
        );
        fs::create_dir_all(target.parent().context("Missing ZIP destination")?)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)?;
        written += io::copy(&mut entry.take(LIMIT - written + 1), &mut file)?;
        ensure!(written <= LIMIT, "Unpacked ZIP exceeds 512 MiB");
        if parts.len() == 2 && parts[1].to_ascii_lowercase().ends_with(".toc") {
            let mut toc = Vec::new();
            File::open(target)?.take(65_536).read_to_end(&mut toc)?;
            let version = String::from_utf8_lossy(&toc)
                .lines()
                .find_map(|line| {
                    line.trim_start_matches('\u{feff}')
                        .strip_prefix("## Version:")
                })
                .map(str::trim)
                .map(str::to_owned);
            manifests.entry(key).or_insert(version);
        }
    }
    ensure!(!folders.is_empty(), "ZIP contains no addons");
    for folder in folders.keys() {
        ensure!(
            manifests.contains_key(folder),
            "ZIP folder {} has no .toc file",
            folders[folder]
        );
    }
    let version = manifests.into_values().flatten().next();
    Ok((folders.into_values().collect(), version))
}

pub fn backup(game: &Game, destination: &Path) -> Result<PathBuf> {
    let source = game.path.join("WTF");
    require_directory(&source)?;
    let root = source.canonicalize()?;
    ensure!(
        !destination.starts_with(&source),
        "Choose a backup directory outside WTF"
    );
    fs::create_dir_all(destination)?;
    ensure!(
        !destination.canonicalize()?.starts_with(root),
        "Choose a backup directory outside WTF"
    );
    let mut file = NamedTempFile::new_in(destination)?;
    let mut zip = ZipWriter::new(file.as_file_mut());
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut entries = WalkDir::new(&source).follow_links(false).into_iter();
    while let Some(entry) = entries.next() {
        let entry = entry?;
        if is_link(&fs::symlink_metadata(entry.path())?) {
            if entry.file_type().is_dir() {
                entries.skip_current_dir();
            }
            continue;
        }
        let relative = entry.path().strip_prefix(&game.path)?;
        let name = relative
            .iter()
            .map(|part| part.to_str().context("Non-UTF-8 backup path"))
            .collect::<Result<Vec<_>>>()?
            .join("/");
        if entry.file_type().is_dir() {
            zip.add_directory(name, options)?;
        } else if entry.file_type().is_file() {
            zip.start_file(name, options)?;
            io::copy(&mut BufReader::new(File::open(entry.path())?), &mut zip)?;
        }
    }
    zip.finish()?.flush()?;
    file.as_file().sync_all()?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let path = destination.join(format!(
        "WTF-{}-{timestamp}.zip",
        game.flavor.folder().trim_matches('_')
    ));
    file.persist_noclobber(&path).map_err(|error| error.error)?;
    Ok(path)
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

fn require_directory(path: &Path) -> Result<()> {
    let metadata =
        fs::symlink_metadata(path).with_context(|| format!("Opening {}", path.display()))?;
    ensure!(
        metadata.is_dir() && !is_link(&metadata),
        "Unsafe directory: {}",
        path.display()
    );
    Ok(())
}

fn ensure_directory(path: &Path) -> Result<PathBuf> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error).with_context(|| format!("Creating {}", path.display())),
    }
    require_directory(path)?;
    Ok(path.to_owned())
}

fn existing_directories(path: &Path) -> Result<BTreeMap<String, String>> {
    let mut names = BTreeMap::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if let Some(name) = entry.file_name().to_str() {
            ensure!(
                names
                    .insert(name.to_ascii_lowercase(), name.to_owned())
                    .is_none(),
                "Case-insensitive addon name collision: {name}"
            );
        }
    }
    Ok(names)
}

fn safe_component(name: &str) -> Result<()> {
    let reserved = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = matches!(reserved.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            reserved.strip_prefix(prefix).is_some_and(|number| {
                matches!(
                    number,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    ensure!(
        !name.is_empty()
            && !name.ends_with(['.', ' '])
            && !device
            && !name
                .chars()
                .any(|ch| ch.is_control() || "<>:\\\"|?*/".contains(ch)),
        "Unsafe ZIP path component: {name}"
    );
    Ok(())
}

fn folder_name(name: &str) -> Result<()> {
    safe_component(name)?;
    if name.starts_with('.')
        || ["WTF", "SavedVariables", "Interface", "AddOns"]
            .iter()
            .any(|reserved| reserved.eq_ignore_ascii_case(name))
    {
        bail!("Reserved addon folder: {name}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Flavor, Source};

    fn fixture() -> (tempfile::TempDir, Game) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("_retail_");
        fs::create_dir_all(path.join("WTF/Account/Test/SavedVariables")).unwrap();
        fs::write(
            path.join("WTF/Account/Test/SavedVariables/Demo.lua"),
            "original",
        )
        .unwrap();
        (
            temp,
            Game {
                flavor: Flavor::Retail,
                path,
            },
        )
    }

    fn archive(path: &Path, entries: &[(&str, &str)]) {
        let mut writer = ZipWriter::new(File::create(path).unwrap());
        for (name, value) in entries {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(value.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }

    fn addon(version: &str) -> Addon {
        Addon {
            id: "cf:42".into(),
            name: "Demo".into(),
            version: version.into(),
            artifact: version.into(),
            source: Source::CurseForge(42),
            folders: vec![],
            icon: String::new(),
        }
    }

    #[test]
    fn updates_only_owned_addons_and_keeps_saved_variables() {
        let (temp, game) = fixture();
        let path = temp.path().join("addon.zip");
        let addons = game.path.join("Interface/AddOns");
        archive(
            &path,
            &[
                ("Demo/Demo.toc", "## Version: 1"),
                ("Demo_Old/Demo_Old.toc", ""),
            ],
        );
        install(&game, &path, addon("1")).unwrap();

        fs::create_dir(addons.join("Unmanaged")).unwrap();
        fs::write(addons.join("Unmanaged/Unmanaged.toc"), "original").unwrap();
        archive(
            &path,
            &[
                ("Demo/Demo.toc", "## Version: 2"),
                ("Unmanaged/Unmanaged.toc", "different"),
            ],
        );
        assert!(install(&game, &path, addon("2")).is_err());
        assert_eq!(library(&game).unwrap()[0].version, "1");

        archive(
            &path,
            &[
                ("Demo/Demo.toc", "## Version: 2"),
                ("Demo_New/Demo_New.toc", ""),
            ],
        );
        install(&game, &path, addon("2")).unwrap();
        assert_eq!(library(&game).unwrap()[0].version, "2");
        assert!(!addons.join("Demo_Old").exists());
        assert_eq!(
            fs::read_to_string(addons.join("Unmanaged/Unmanaged.toc")).unwrap(),
            "original"
        );
        let archive = backup(&game, &temp.path().join("backups")).unwrap();
        let mut zip = ZipArchive::new(File::open(archive).unwrap()).unwrap();
        let mut value = String::new();
        zip.by_name("WTF/Account/Test/SavedVariables/Demo.lua")
            .unwrap()
            .read_to_string(&mut value)
            .unwrap();
        assert_eq!(value, "original");
    }

    #[test]
    fn interrupted_update_recovers_the_original_on_next_open() {
        let (temp, game) = fixture();
        let path = temp.path().join("addon.zip");
        archive(&path, &[("Demo/Demo.toc", "## Version: 1")]);
        install(&game, &path, addon("1")).unwrap();
        let lib = Library::open(&game).unwrap();
        let dir = lib.dir.join("transaction");
        fs::create_dir_all(dir.join("new")).unwrap();
        fs::create_dir_all(dir.join("old")).unwrap();
        write_json(
            &dir.join("journal.json"),
            &Journal {
                revision: 2,
                old: vec!["Demo".into()],
                new: vec!["Demo".into()],
            },
        )
        .unwrap();
        fs::rename(lib.addons.join("Demo"), dir.join("old/Demo")).unwrap();
        fs::create_dir(lib.addons.join("Demo")).unwrap();
        fs::write(lib.addons.join("Demo/Demo.toc"), "broken update").unwrap();
        let original = lib.addons.join("Demo/Demo.toc");
        drop(lib);
        assert_eq!(library(&game).unwrap()[0].version, "1");
        assert_eq!(fs::read_to_string(original).unwrap(), "## Version: 1");
        assert!(!dir.exists());
    }

    #[test]
    fn zip_rejects_traversal_and_reserved_folders() {
        let (temp, game) = fixture();
        let path = temp.path().join("addon.zip");
        for unsafe_path in [
            "../WTF/evil.toc",
            "WTF/evil.toc",
            "Demo/../evil.toc",
            "SavedVariables/evil.toc",
        ] {
            archive(&path, &[(unsafe_path, "invalid")]);
            assert!(install(&game, &path, addon("1")).is_err(), "{unsafe_path}");
        }
        assert!(library(&game).unwrap().is_empty());
    }
}
