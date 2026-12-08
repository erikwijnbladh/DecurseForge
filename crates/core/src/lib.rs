mod discovery;
mod install;
pub mod providers;

pub use discovery::{detect, discover_roots, import_curseforge};
pub use install::{backup, import_entries, install, library};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Flavor {
    Retail,
    Forever,
    Classic,
    Era,
    Anniversary,
    Ptr,
    ClassicPtr,
    Beta,
    ClassicBeta,
}

impl Flavor {
    pub const ALL: [Self; 9] = [
        Self::Retail,
        Self::Forever,
        Self::Classic,
        Self::Era,
        Self::Anniversary,
        Self::Ptr,
        Self::ClassicPtr,
        Self::Beta,
        Self::ClassicBeta,
    ];

    pub fn folder(self) -> &'static str {
        match self {
            Self::Retail => "_retail_",
            Self::Forever => "_forever_",
            Self::Classic => "_classic_",
            Self::Era => "_classic_era_",
            Self::Anniversary => "_anniversary_",
            Self::Ptr => "_ptr_",
            Self::ClassicPtr => "_classic_ptr_",
            Self::Beta => "_beta_",
            Self::ClassicBeta => "_classic_beta_",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Retail => "Retail",
            Self::Forever => "WoW: Forever",
            Self::Classic => "Classic",
            Self::Era => "Classic Era",
            Self::Anniversary => "TBC / Anniversary",
            Self::Ptr => "PTR",
            Self::ClassicPtr => "Classic PTR",
            Self::Beta => "Beta",
            Self::ClassicBeta => "Classic Beta",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Game {
    pub flavor: Flavor,
    pub path: PathBuf,
}

#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub games: Vec<Game>,
    pub selected: usize,
}

impl Settings {
    pub fn load() -> Result<Self> {
        read_json(&config_dir()?.join("settings.json"))
    }

    pub fn save(&self) -> Result<()> {
        write_json(&config_dir()?.join("settings.json"), self)
    }

    pub fn add_games(&mut self, games: Vec<Game>) {
        for game in games {
            if !self.games.contains(&game) {
                self.games.push(game);
            }
        }
    }
}

pub fn config_dir() -> Result<PathBuf> {
    Ok(
        directories::ProjectDirs::from("io", "DecurseForge", "DecurseForge")
            .context("Could not locate application data directory")?
            .data_dir()
            .to_owned(),
    )
}

pub fn downloads_dir() -> Option<PathBuf> {
    directories::UserDirs::new()?
        .download_dir()
        .map(Path::to_owned)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Source {
    CurseForge(u64),
    GitHub(String),
    WoWInterface(u64),
    Tukui(String),
    Local,
}

impl Source {
    pub fn name(&self) -> &'static str {
        match self {
            Self::CurseForge(_) => "CurseForge",
            Self::GitHub(_) => "GitHub",
            Self::WoWInterface(_) => "WoWInterface",
            Self::Tukui(_) => "Tukui",
            Self::Local => "Local ZIP",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Addon {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: Source,
    pub artifact: String,
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub icon: String,
}

fn read_json<T: Default + for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    match fs::File::open(path) {
        Ok(file) => serde_json::from_reader(BufReader::new(file))
            .with_context(|| format!("Reading {}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error.into()),
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let dir = path.parent().context("Missing data directory")?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.write_all(b"\n")?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}
