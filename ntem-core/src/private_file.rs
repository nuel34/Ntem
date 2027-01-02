//! Files that only this user can read, such as settings and what was copied.

use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

/// Replaces `path` with `data`, all at once. Makes its folder if needed.
pub fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    let replace = || {
        // A leftover file would keep its old permissions.
        let _ = fs::remove_file(&temporary);
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?
            .write_all(data)?;
        fs::rename(&temporary, path)
    };
    replace().inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

/// Hides what an earlier version left open to others.
pub fn hide(path: &Path) {
    let open = |data: fs::Metadata| data.is_file() && data.permissions().mode() & 0o077 != 0;
    if path.metadata().is_ok_and(open) {
        if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(0o600)) {
            eprintln!("Could not make {} private: {error}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_else_can_read_them() {
        let folder = std::env::temp_dir().join(format!("ntem-private-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join("new/settings.json");
        let mode = || path.metadata().unwrap().permissions().mode() & 0o777;
        let open = |path: &Path| fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();

        write(&path, b"one").unwrap();
        assert_eq!(mode(), 0o600);
        // As before, and with something left behind by a crash.
        open(&path);
        let leftover = path.with_extension("tmp");
        fs::write(&leftover, "x").unwrap();
        open(&leftover);
        write(&path, b"two").unwrap();
        assert_eq!((mode(), fs::read(&path).unwrap()), (0o600, b"two".to_vec()));
        assert!(!leftover.exists());

        open(&path);
        hide(&path);
        assert_eq!(mode(), 0o600);
        hide(&folder.join("missing"));
        fs::remove_dir_all(&folder).unwrap();
    }
}
