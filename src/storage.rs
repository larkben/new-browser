use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: Theme,
    pub bookmarks: Vec<Bookmark>,
    pub focus_enabled: bool,
    pub blocked_sites: Vec<String>,
    pub adblock_enabled: bool,
}

impl Default for Preferences {
    fn default() -> Self { Self { theme: Theme::default(), bookmarks: Vec::new(), focus_enabled: false, blocked_sites: Vec::new(), adblock_enabled: true } }
}

pub fn path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("current-browser").join("preferences.json"))
}

pub fn load(path: &Path) -> io::Result<Preferences> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(error) => Err(error),
    }
}

pub fn save(path: &Path, preferences: &Preferences) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("No preferences directory"))?;
    fs::create_dir_all(parent)?;
    let bytes = serde_json::to_vec_pretty(preferences).map_err(io::Error::other)?;
    // Never follow an existing temporary-file symlink or expose saved browsing data to other users.
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    for sequence in 0..100 {
        let temp = path.with_extension(format!("json.{}.{}.tmp", std::process::id(), sequence));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        match options.open(&temp) {
            Ok(mut file) => {
                if let Err(error) = file
                    .write_all(&bytes)
                    .and_then(|_| file.sync_all())
                    .and_then(|_| fs::rename(&temp, path))
                {
                    let _ = fs::remove_file(&temp);
                    return Err(error);
                }
                return Ok(());
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Could not allocate a temporary preferences file",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_round_trip() {
        let preferences = Preferences {
            theme: Theme::Dark,
            bookmarks: vec![Bookmark {
                title: "Example".into(),
                url: "https://example.com/".into(),
            }],
            ..Preferences::default()
        };
        let json = serde_json::to_string(&preferences).unwrap();
        let restored: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.theme, Theme::Dark);
        assert_eq!(restored.bookmarks[0].url, "https://example.com/");
        assert!(serde_json::from_str::<Preferences>("not json").is_err());
    }

    #[test]
    fn preferences_are_saved_and_loaded_from_disk() {
        let dir = std::env::temp_dir().join(format!(
            "current-browser-storage-test-{}",
            std::process::id()
        ));
        let path = dir.join("preferences.json");
        let preferences = Preferences {
            theme: Theme::Light,
            bookmarks: vec![Bookmark {
                title: "Example".into(),
                url: "https://example.com/".into(),
            }],
            ..Preferences::default()
        };
        save(&path, &preferences).unwrap();
        let restored = load(&path).unwrap();
        assert_eq!(restored.theme, Theme::Light);
        assert_eq!(restored.bookmarks[0].title, "Example");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
