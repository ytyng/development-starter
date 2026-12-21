use std::path::PathBuf;

/// Settings for the directories to scan
pub struct DirectoryConfig;

/// The home directory. Windows has no HOME (it is set only when launched from Git Bash), so read
/// USERPROFILE
pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    const VARIABLE: &str = "USERPROFILE";
    #[cfg(not(windows))]
    const VARIABLE: &str = "HOME";
    PathBuf::from(std::env::var(VARIABLE).unwrap_or_else(|_| "/Users/default".to_string()))
}

impl DirectoryConfig {
    /// Directory paths to scan in workspace
    pub fn get_workspace_scan_dirs() -> Vec<PathBuf> {
        vec![home_dir().join("workspace")]
    }

    /// Directory paths to scan in home-files
    pub fn get_home_files_scan_dirs() -> Vec<PathBuf> {
        vec![home_dir().join("home-files")]
    }

    /// Returns all the directories to scan, joined
    pub fn get_all_scan_dirs() -> Vec<PathBuf> {
        let mut dirs = Self::get_workspace_scan_dirs();
        dirs.extend(Self::get_home_files_scan_dirs());
        dirs
    }
}
