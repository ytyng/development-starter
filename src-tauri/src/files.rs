//! Writing files.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Writes to a temporary file and then replaces the file. Writing directly would also break the previous
/// contents if it fails partway (a full disk and so on)
pub fn replace(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let target = follow_links(path)?;
    let mut temporary = OsString::from(&target);
    temporary.push(".tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, &target)
}

/// Replacing a symlink itself would cut it off from the real file, kept in dotfiles for example.
/// `fs::canonicalize` does not do: it fails when the real file does not exist yet
fn follow_links(path: &Path) -> io::Result<PathBuf> {
    const MAX_LINKS: usize = 40;
    let mut target = path.to_path_buf();
    for _ in 0..MAX_LINKS {
        if !fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.is_symlink()) {
            return Ok(target);
        }
        let link = fs::read_link(&target)?;
        target = target.parent().unwrap_or(Path::new("")).join(link);
    }
    Err(io::Error::other("too many levels of symbolic links"))
}
