//! Files only the server's own user may read: sealed credentials, token
//! digests.

use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::Path;

/// Replaces `path` with `bytes`, whole or not at all. The file is made with
/// mode 0600 on Unix, so no other user can read it at any moment.
///
/// # Errors
///
/// Any error of the file system; `path` is then unchanged.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    // Left over from a crash, perhaps with other permissions.
    match std::fs::remove_file(&tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn the_file_is_the_owners_alone_even_over_a_leftover() {
        let dir = std::env::temp_dir().join(format!("aegis-private-{}", uuid::Uuid::new_v4()));
        let path = dir.join("state.json");
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(path.with_extension("tmp"), b"leftover").expect("leftover");
        super::write(&path, b"one").expect("written");
        super::write(&path, b"two").expect("replaced");
        assert_eq!(std::fs::read(&path).expect("read"), b"two");
        let mode = std::fs::metadata(&path).expect("file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!path.with_extension("tmp").exists());
        std::fs::remove_dir_all(&dir).expect("clean up");
    }
}
