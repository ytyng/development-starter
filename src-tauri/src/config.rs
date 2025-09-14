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

    // /// プロジェクトとして直接追加するディレクトリパス
    // pub fn get_direct_project_dirs() -> Vec<PathBuf> {
    //     let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/Users/default".to_string());
    //     vec![
    //         PathBuf::from(&home_dir).join("home-files").join("scratch"),
    //         PathBuf::from(&home_dir).join("home-files").join("python"),
    //         PathBuf::from(&home_dir).join("home-files").join("rust"),
    //     ]
    // }
}
