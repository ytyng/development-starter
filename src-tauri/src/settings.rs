//! The app's settings, saved in a JSON file.
//! For launching at login the OS side (LaunchAgent) is the source of truth, so it is not held here.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const DEFAULT_HOTKEY: &str = "ctrl+alt+space";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The hotkey that shows and hides the main window. `None` registers nothing.
    /// In a file without the key it is the default hotkey; if `null` is written, nothing is
    /// registered
    pub hotkey: Option<String>,
    pub show_window_on_launch: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            hotkey: Some(DEFAULT_HOTKEY.to_string()),
            show_window_on_launch: true,
        }
    }
}

impl Settings {
    /// When the file is missing or cannot be read, run with the defaults, so that a setting that
    /// cannot be read does not keep the app from starting
    pub fn load(path: &Path) -> Settings {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Settings::default()
            }
            Err(error) => {
                eprintln!("Failed to read {}: {}", path.display(), error);
                return Settings::default();
            }
        };
        serde_json::from_str(&text).unwrap_or_else(|error| {
            eprintln!("Invalid settings in {}: {}", path.display(), error);
            Settings::default()
        })
    }

    /// Writes to a temporary file and then replaces the file. Writing directly would also break the
    /// previous settings if it fails partway (a full disk and so on)
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let failed =
            |error: std::io::Error| format!("Failed to save {}: {}", path.display(), error);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(failed)?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| format!("Failed to serialize settings: {}", error))?;
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, text + "\n").map_err(failed)?;
        fs::rename(&temporary, path).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Uses a separate temporary folder for each test and deletes it at the end
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "development-starter-settings-{}-{}",
                std::process::id(),
                name
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        // Arrange
        let dir = TempDir::new("missing");

        // Act
        let settings = Settings::load(&dir.0.join("settings.json"));

        // Assert
        assert_eq!(settings.hotkey.as_deref(), Some("ctrl+alt+space"));
        assert!(settings.show_window_on_launch);
    }

    #[test]
    fn a_key_missing_from_the_file_takes_its_default() {
        // Arrange
        let dir = TempDir::new("partial");
        let path = dir.0.join("settings.json");
        fs::write(&path, r#"{"show_window_on_launch": false}"#).unwrap();

        // Act
        let settings = Settings::load(&path);

        // Assert
        assert_eq!(settings.hotkey.as_deref(), Some(DEFAULT_HOTKEY));
        assert!(!settings.show_window_on_launch);
    }

    #[test]
    fn a_null_hotkey_means_no_hotkey_rather_than_the_default() {
        // Arrange
        let dir = TempDir::new("null-hotkey");
        let path = dir.0.join("settings.json");
        fs::write(&path, r#"{"hotkey": null}"#).unwrap();

        // Act
        let settings = Settings::load(&path);

        // Assert
        assert_eq!(settings.hotkey, None);
        assert!(settings.show_window_on_launch);
    }

    #[test]
    fn a_broken_file_gives_the_defaults() {
        // Arrange
        let dir = TempDir::new("broken");
        let path = dir.0.join("settings.json");
        fs::write(&path, "{ not json").unwrap();

        // Act
        let settings = Settings::load(&path);

        // Assert
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn saved_settings_are_read_back_including_a_cleared_hotkey() {
        // Arrange: the folder to save in does not exist yet
        let dir = TempDir::new("roundtrip");
        let path = dir.0.join("nested").join("settings.json");
        let settings = Settings {
            hotkey: None,
            show_window_on_launch: false,
        };

        // Act
        settings.save(&path).unwrap();
        let loaded = Settings::load(&path);

        // Assert
        assert_eq!(loaded, settings);
    }

    #[test]
    fn saving_replaces_the_previous_file_and_leaves_only_that_file() {
        // Arrange
        let dir = TempDir::new("replace");
        let path = dir.0.join("settings.json");
        Settings::default().save(&path).unwrap();
        let changed = Settings {
            hotkey: Some("cmd+f5".to_string()),
            show_window_on_launch: false,
        };

        // Act
        changed.save(&path).unwrap();

        // Assert
        assert_eq!(Settings::load(&path), changed);
        let names: Vec<String> = fs::read_dir(&dir.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["settings.json"]);
    }
}
