use std::path::PathBuf;

/// スキャン対象のディレクトリ設定
pub struct DirectoryConfig;

/// ホームディレクトリ。Windows は HOME を持たない (Git Bash から起動した時だけ入っている) ので USERPROFILE を読む
pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    const VARIABLE: &str = "USERPROFILE";
    #[cfg(not(windows))]
    const VARIABLE: &str = "HOME";
    PathBuf::from(std::env::var(VARIABLE).unwrap_or_else(|_| "/Users/default".to_string()))
}

impl DirectoryConfig {
    /// workspace 内をスキャンするディレクトリパス
    pub fn get_workspace_scan_dirs() -> Vec<PathBuf> {
        vec![home_dir().join("workspace")]
    }

    /// home-files 内をスキャンするディレクトリパス
    pub fn get_home_files_scan_dirs() -> Vec<PathBuf> {
        vec![home_dir().join("home-files")]
    }

    /// スキャン対象ディレクトリをすべて結合して返す
    pub fn get_all_scan_dirs() -> Vec<PathBuf> {
        let mut dirs = Self::get_workspace_scan_dirs();
        dirs.extend(Self::get_home_files_scan_dirs());
        dirs
    }
}
