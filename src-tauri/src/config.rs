use std::path::PathBuf;

/// スキャン対象のディレクトリ設定
pub struct DirectoryConfig;

impl DirectoryConfig {
    /// workspace 内をスキャンするディレクトリパス
    pub fn get_workspace_scan_dirs() -> Vec<PathBuf> {
        let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/Users/default".to_string());
        vec![PathBuf::from(&home_dir).join("workspace")]
    }

    /// home-files 内をスキャンするディレクトリパス
    pub fn get_home_files_scan_dirs() -> Vec<PathBuf> {
        let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/Users/default".to_string());
        vec![PathBuf::from(&home_dir).join("home-files")]
    }
}
