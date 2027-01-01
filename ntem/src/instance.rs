//! Keeps Ntem to one running copy, and lets a second `ntem` control the first.
//!
//! Desktops can bind any shortcut to `ntem --toggle`, which needs neither the
//! shortcuts portal nor access to `/dev/input`.

use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Show,
    Toggle,
    /// Opens the app or command with this ID.
    Open(String),
}

/// Far more than any ID needs.
const LONGEST: u64 = 2048;

impl Request {
    fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Show => b"s".to_vec(),
            Self::Toggle => b"t".to_vec(),
            Self::Open(id) => [b"o", id.as_bytes()].concat(),
        }
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        match bytes.split_first()? {
            (b's', []) => Some(Self::Show),
            (b't', []) => Some(Self::Toggle),
            (b'o', id) if !id.is_empty() => {
                Some(Self::Open(String::from_utf8(id.to_vec()).ok()?))
            }
            _ => None,
        }
    }
}

/// The per-user runtime directory is only accessible to its owner.
pub fn socket_path() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|dir| PathBuf::from(dir).join("ntem.sock"))
}

/// Passes `request` to the running copy. Returns `false` if there is none.
pub fn send(path: &Path, request: &Request) -> bool {
    UnixStream::connect(path)
        .and_then(|mut stream| stream.write_all(&request.to_bytes()))
        .is_ok()
}

/// Calls `handle` for each request from another copy, on a background thread.
pub fn listen(path: &Path, handle: impl Fn(Request) + Send + 'static) -> std::io::Result<()> {
    // Only called when nothing answered, so a socket here was left by a crash.
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::thread::Builder::new()
        .name("ntem-instance".to_string())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut bytes = Vec::new();
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                if stream.take(LONGEST).read_to_end(&mut bytes).is_ok() {
                    if let Some(request) = Request::from_bytes(&bytes) {
                        handle(request);
                    }
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn requests_reach_the_running_copy_and_replace_a_stale_socket() {
        let path = std::env::temp_dir().join(format!("ntem-test-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert!(!send(&path, &Request::Toggle));

        drop(UnixListener::bind(&path).unwrap());
        // A program that another test starts just now can hold it open a moment.
        let started = std::time::Instant::now();
        while send(&path, &Request::Toggle) {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }

        let (tx, rx) = mpsc::channel();
        listen(&path, move |request| tx.send(request).unwrap()).unwrap();
        UnixStream::connect(&path).unwrap().write_all(b"?").unwrap();
        assert!(send(&path, &Request::Toggle));
        assert!(send(&path, &Request::Show));
        let open = Request::Open("Google Photos".to_string());
        assert!(send(&path, &open));

        let wait = Duration::from_secs(2);
        assert_eq!(rx.recv_timeout(wait).unwrap(), Request::Toggle);
        assert_eq!(rx.recv_timeout(wait).unwrap(), Request::Show);
        assert_eq!(rx.recv_timeout(wait).unwrap(), open);
        std::fs::remove_file(&path).unwrap();
    }
}
