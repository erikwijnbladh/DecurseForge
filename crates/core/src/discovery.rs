use crate::{Addon, Flavor, Game, Source};
use anyhow::{Context, Result};
use serde_json::Value;
use std::env;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

pub fn discover_roots() -> Vec<Game> {
    let mut roots = vec![
        PathBuf::from("C:/Program Files (x86)/World of Warcraft"),
        PathBuf::from("C:/Program Files/World of Warcraft"),
        PathBuf::from("/Applications/World of Warcraft"),
    ];
    if let Some(home) = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned()) {
        roots.extend([
            home.join("Games/World of Warcraft"),
            home.join("Games/world-of-warcraft/drive_c/Program Files (x86)/World of Warcraft"),
            home.join(".wine/drive_c/Program Files (x86)/World of Warcraft"),
        ]);
    }
    if let Some(root) = env::var_os("WOW_DIRECTORY") {
        roots.insert(0, root.into());
    }
    roots.iter().flat_map(|root| detect(root)).collect()
}

pub fn detect(root: &Path) -> Vec<Game> {
    Flavor::ALL
        .into_iter()
        .filter_map(|flavor| {
            let path = if root.file_name()?.eq_ignore_ascii_case(flavor.folder()) {
                root.to_owned()
            } else {
                root.join(flavor.folder())
            };
            let path = fs::canonicalize(path).ok()?;
            path.is_dir().then_some(Game { flavor, path })
        })
        .collect()
}

pub fn import_curseforge(game: &Game, file: &Path) -> Result<usize> {
    let document: Value = serde_json::from_reader(BufReader::new(File::open(file)?))?;
    let installed = document
        .get("installedAddons")
        .or_else(|| document.get("InstalledAddons"))
        .or_else(|| document.get("InstalledAddOns"))
        .or_else(|| document.as_array().map(|_| &document))
        .context("No installed addon list in AddonGameInstance.json")?;
    let entries = installed
        .as_array()
        .context("Installed addons must be an array")?;
    let addons = entries
        .iter()
        .filter_map(|entry| {
            let id = get(entry, &["addonID", "addonId", "id", "AddonId"]).and_then(number)?;
            let name = string(entry, &["name", "Name"]).unwrap_or_else(|| format!("Addon {id}"));
            let installed_file = get(entry, &["installedFile", "InstalledFile"]).unwrap_or(entry);
            let artifact = get(installed_file, &["id", "Id", "fileId"])
                .and_then(number)
                .or_else(|| get(entry, &["installedFileId", "installedFileID"]).and_then(number))
                .map(|value| value.to_string())
                .unwrap_or_default();
            let version = string(installed_file, &["displayName", "DisplayName", "fileName"])
                .or_else(|| string(entry, &["installedVersion", "InstalledVersion"]))
                .unwrap_or_default();
            let folders = get(installed_file, &["modules", "Modules"])
                .or_else(|| get(entry, &["installedFolders", "modules", "InstalledFolders"]))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    item.as_str().map(str::to_owned).or_else(|| {
                        string(item, &["foldername", "folderName", "name", "FolderName"])
                    })
                })
                .collect();
            Some(Addon {
                id: format!("cf:{id}"),
                name,
                version,
                source: Source::CurseForge(id),
                artifact,
                folders,
                icon: String::new(),
            })
        })
        .collect();
    crate::import_entries(game, addons)
}

fn get<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|key| value.get(key))
}

fn string(value: &Value, keys: &[&str]) -> Option<String> {
    get(value, keys)?.as_str().map(str::to_owned)
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_existing_curseforge_folders_without_touching_the_source() {
        let temp = tempfile::tempdir().unwrap();
        let game = Game {
            flavor: Flavor::Era,
            path: temp.path().join("_classic_era_"),
        };
        fs::create_dir_all(game.path.join("Interface/AddOns/Example")).unwrap();
        let path = game.path.join("AddonGameInstance.json");
        let source = r#"{"installedAddons":[{"addonID":42,"name":"Example","installedFile":{
            "id":124,"displayName":"1.0","modules":[{"foldername":"Example"},{"foldername":"Missing"}]}}]}"#;
        fs::write(&path, source).unwrap();
        assert_eq!(import_curseforge(&game, &path).unwrap(), 1);
        assert_eq!(import_curseforge(&game, &path).unwrap(), 0);
        let installed = crate::library(&game).unwrap();
        assert_eq!(installed[0].folders, ["Example"]);
        assert_eq!(installed[0].source, Source::CurseForge(42));
        assert_eq!(installed[0].artifact, "124");
        assert_eq!(fs::read_to_string(path).unwrap(), source);
    }
}
