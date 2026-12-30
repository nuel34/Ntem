//! Gives one job the rights it was allowed, without another question.
//!
//! The AUR and Omarchy's updater run as the user, and call `sudo` whenever they
//! need more. After the desktop has asked for the password, once, `pkexec` starts
//! `ntem --allow-job` as root. That runs the job as the user again, in a view of
//! the files where `sudo` is Ntem, which passes each call back here. Only the
//! processes of this job are answered, and it all ends with the job. Everywhere
//! else, `sudo` is what it always was.

use serde::{Deserialize, Serialize};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        linux::net::SocketAddrExt,
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::MetadataExt,
            net::{SocketAddr, UnixListener, UnixStream},
            process::{CommandExt, ExitStatusExt},
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
};

/// Starts the part that is root.
pub const ALLOW: &str = "--allow-job";
/// Starts the job through it.
pub const ASK: &str = "--ask-for-job";
/// What the part that is root says once it runs.
pub const ALLOWED: &str = "ntem: allowed";
/// Tells the programs of the job where to ask.
const NAME: &str = "NTEM_JOB";
const SUDO: &str = "/usr/bin/sudo";
const LONGEST: u64 = 8 * 1024 * 1024;

/// Hides `sudo` behind Ntem for what follows, and nothing else.
const HIDE: &str = r#"/usr/bin/mount --bind "$1" "$2" || exit; shift 2; exec "$@""#;

/// A command, whose files and folder are those of the process that asks.
#[derive(Serialize, Deserialize)]
struct Request {
    arguments: Vec<Vec<u8>>,
    environment: Vec<(Vec<u8>, Vec<u8>)>,
}

fn address(name: &str) -> std::io::Result<SocketAddr> {
    SocketAddr::from_abstract_name(name)
}

/// Where the job will ask, to be handed to the part that is root.
pub fn listen() -> std::io::Result<(String, OwnedFd)> {
    let name = format!("ntem-job-{}", std::process::id());
    Ok((name.clone(), UnixListener::bind_addr(&address(&name)?)?.into()))
}

/// The command that runs `line` as the user, with `name` from `listen`.
pub fn command(line: &str, name: &str) -> Command {
    let mut command = Command::new("/proc/self/exe");
    command.args([ASK, line]).env(NAME, name);
    command
}

/// What `ntem` does when it is called `sudo`, or starts the job.
pub fn ask(arguments: Vec<OsString>) -> i32 {
    let request = Request {
        arguments: arguments.into_iter().map(OsStringExt::into_vec).collect(),
        environment: std::env::vars_os().map(|(k, v)| (k.into_vec(), v.into_vec())).collect(),
    };
    let answer = std::env::var(NAME).ok().and_then(|name| {
        let mut stream = UnixStream::connect_addr(&address(&name).ok()?).ok()?;
        let mut line = serde_json::to_vec(&request).ok()?;
        line.push(b'\n');
        stream.write_all(&line).ok()?;
        let mut status = [0; 4];
        stream.read_exact(&mut status).ok()?;
        Some(i32::from_le_bytes(status))
    });
    answer.unwrap_or_else(|| {
        eprintln!("sudo: Ntem does not allow this");
        1
    })
}

struct User {
    id: u32,
    group: u32,
    name: String,
}

struct Peer {
    process: u32,
    user: u32,
    group: u32,
}

/// The part that is root. Its input is the socket from `listen`.
pub fn allow() -> i32 {
    // SAFETY: these only tell numbers.
    let (root, asker) = unsafe { (libc::geteuid() == 0, libc::getppid() as u32) };
    let user = std::env::var("PKEXEC_UID").ok().and_then(|id| id.parse::<u32>().ok());
    // SAFETY: the input belongs to nobody else, and is closed only once.
    let listener = unsafe { UnixListener::from_raw_fd(0) };
    let (true, Some(user), Ok(_)) = (root, user, listener.local_addr()) else {
        eprintln!("This is for Ntem itself");
        return 2;
    };
    println!("{ALLOWED}");
    let _ = std::io::stdout().flush();

    let job = Arc::new(AtomicU32::new(0));
    let over = Arc::new(AtomicBool::new(false));
    loop {
        // SAFETY: as above. It changes when the process that asked has ended.
        if over.load(Ordering::SeqCst) || unsafe { libc::getppid() } as u32 != asker {
            return 0;
        }
        if !wait_for(&[listener.as_raw_fd()], 200)[0] {
            continue;
        }
        let Ok((stream, _)) = listener.accept() else { return 1 };
        let Some(peer) = peer(&stream).filter(|peer| peer.user == user) else { continue };
        let starts = job.load(Ordering::SeqCst) == 0;
        // First the job itself, and then only what it started.
        let from = if starts { asker } else { std::process::id() };
        if !comes_from(peer.process, from) {
            continue;
        }
        if starts {
            job.store(u32::MAX, Ordering::SeqCst);
        }
        let (job, over) = (job.clone(), over.clone());
        std::thread::spawn(move || {
            let status = serve(&stream, &peer, starts, &job).unwrap_or(1);
            let _ = (&stream).write_all(&status.to_le_bytes());
            if starts {
                over.store(true, Ordering::SeqCst);
            }
        });
    }
}

fn peer(stream: &UnixStream) -> Option<Peer> {
    let mut found = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `found` has room for `size` bytes.
    let failed = unsafe {
        let place = std::ptr::addr_of_mut!(found).cast();
        libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, place, &mut size)
    };
    (failed == 0 && found.pid > 0)
        .then(|| Peer { process: found.pid as u32, user: found.uid, group: found.gid })
}

fn parent(process: u32) -> Option<u32> {
    let about = std::fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    // The name of the program comes first, and may hold anything.
    about.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

fn comes_from(process: u32, ancestor: u32) -> bool {
    let mut next = Some(process);
    for _ in 0..1000 {
        match next {
            Some(found) if found == ancestor => return true,
            Some(found) if found > 1 => next = parent(found),
            _ => return false,
        }
    }
    false
}

/// A file that stands for a process, so that its number can't be mistaken.
fn open_process(process: u32) -> Option<OwnedFd> {
    // SAFETY: the file that comes back belongs to nobody else.
    unsafe {
        let file = libc::syscall(libc::SYS_pidfd_open, process as libc::pid_t, 0);
        (file >= 0).then(|| OwnedFd::from_raw_fd(file as RawFd))
    }
}

fn file_of(process: &OwnedFd, number: RawFd) -> Stdio {
    // SAFETY: as above.
    unsafe {
        let file = libc::syscall(libc::SYS_pidfd_getfd, process.as_raw_fd(), number, 0);
        if file < 0 {
            return Stdio::null();
        }
        Stdio::from(File::from_raw_fd(file as RawFd))
    }
}

fn serve(stream: &UnixStream, peer: &Peer, starts: bool, job: &AtomicU32) -> Option<i32> {
    let asking = open_process(peer.process)?;
    let mut line = Vec::new();
    BufReader::new(stream.take(LONGEST)).read_until(b'\n', &mut line).ok()?;
    let request: Request = serde_json::from_slice(&line).ok()?;
    let arguments: Vec<_> = request.arguments.into_iter().map(OsString::from_vec).collect();
    let user = User { id: peer.user, group: peer.group, name: name_of(peer.user)? };

    let shim = own_path()?;
    let mut command = if starts {
        let mut command = Command::new("/usr/bin/unshare");
        command
            .args(["--mount", "--propagation", "slave", "/bin/sh", "-c", HIDE, "ntem"])
            .args([shim.as_os_str(), OsStr::new(SUDO), OsStr::new("/usr/bin/setpriv")])
            .arg(format!("--reuid={}", user.id))
            .arg(format!("--regid={}", user.group))
            .args(["--init-groups", "--", "/bin/sh", "-c"])
            .args(arguments);
        command
    } else {
        let mut command = Command::new(SUDO);
        command.args(for_user(arguments, &user));
        command
    };
    command
        .env_clear()
        .envs(
            request
                .environment
                .into_iter()
                .map(|(name, value)| (OsString::from_vec(name), OsString::from_vec(value)))
                // These would change what root runs.
                .filter(|(name, _)| !name.as_bytes().starts_with(b"LD_")),
        )
        .current_dir(format!("/proc/{}/cwd", peer.process))
        .stdin(file_of(&asking, 0))
        .stdout(file_of(&asking, 1))
        .stderr(file_of(&asking, 2));
    // SAFETY: these calls are allowed between fork and exec.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if starts {
                // The programs of the job expect a terminal, if there is one.
                libc::ioctl(1, libc::TIOCSCTTY, 1);
            }
            Ok(())
        });
    }
    let child = command.spawn().ok()?;
    drop(command);
    if starts {
        job.store(child.id(), Ordering::SeqCst);
    }
    let status = wait(child, stream, if starts { libc::SIGHUP } else { libc::SIGTERM })?;
    if !starts {
        hide_again(job.load(Ordering::SeqCst), &shim);
    }
    Some(status)
}

/// Waits for the end, and passes it on when the one who asked has given up.
fn wait(mut child: Child, stream: &UnixStream, signal: i32) -> Option<i32> {
    let running = open_process(child.id())?;
    loop {
        let ready = wait_for(&[running.as_raw_fd(), stream.as_raw_fd()], -1);
        if ready[1] && !ready[0] {
            // SAFETY: the child has not been waited for, so the number is its own.
            unsafe { libc::kill(child.id() as libc::pid_t, signal) };
        }
        if ready[0] || ready[1] {
            let status = child.wait().ok()?;
            return Some(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)));
        }
    }
}

fn wait_for(files: &[RawFd], time: i32) -> Vec<bool> {
    let events = libc::POLLIN;
    let mut wanted: Vec<_> =
        files.iter().map(|&fd| libc::pollfd { fd, events, revents: 0 }).collect();
    // SAFETY: the list has this many entries.
    unsafe { libc::poll(wanted.as_mut_ptr(), wanted.len() as libc::nfds_t, time) };
    wanted.iter().map(|entry| entry.revents != 0).collect()
}

/// An update of `sudo` puts the real one back in sight.
fn hide_again(job: u32, shim: &Path) {
    let seen = std::fs::metadata(format!("/proc/{job}/root{SUDO}"));
    let (Ok(seen), Ok(real)) = (seen, std::fs::metadata(SUDO)) else { return };
    if (seen.dev(), seen.ino()) == (real.dev(), real.ino()) {
        let _ = Command::new("/usr/bin/nsenter")
            .args(["--mount", "--target", &job.to_string(), "/usr/bin/mount", "--bind"])
            .args([shim, Path::new(SUDO)])
            .stdin(Stdio::null())
            .status();
    }
}

/// This program, also when an update has replaced it.
pub fn own_path() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.into_os_string().into_vec();
    let path = path.strip_suffix(b" (deleted)").unwrap_or(&path);
    Some(PathBuf::from(OsStr::from_bytes(path)))
}

fn name_of(user: u32) -> Option<String> {
    let answer = Command::new("/usr/bin/id").args(["-nu", &user.to_string()]).output().ok()?;
    let name = String::from_utf8(answer.stdout).ok()?.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// Root calls `sudo` here, so it would name root as the one who asked. Puts the
/// user there instead, right before the command.
fn for_user(mut arguments: Vec<OsString>, user: &User) -> Vec<OsString> {
    const WITH_VALUE: [&str; 11] = [
        "--chdir", "--chroot", "--close-from", "--command-timeout", "--group", "--host",
        "--other-user", "--prompt", "--role", "--type", "--user",
    ];
    let mut at = 0;
    while let Some(argument) = arguments.get(at).map(|argument| argument.to_string_lossy()) {
        if argument == "--" {
            at += 1;
            break;
        }
        if let Some(name) = argument.strip_prefix("--") {
            let known = WITH_VALUE.contains(&argument.as_ref());
            if ["edit", "list", "login", "shell", "validate"].contains(&name) {
                return arguments;
            }
            at += 1 + usize::from(known);
        } else if let Some(letters) = argument.strip_prefix('-').filter(|rest| !rest.is_empty()) {
            // The rest of the word is the value, or else the next one.
            let value = letters.find(|letter| "CDghpRrtTUu".contains(letter));
            let flags = &letters[..value.unwrap_or(letters.len())];
            if flags.contains(['e', 'i', 'l', 's', 'v', 'K']) {
                return arguments;
            }
            at += 1 + usize::from(value.is_some_and(|value| value + 1 == letters.len()));
        } else {
            break;
        }
    }
    if at < arguments.len() {
        let names = [
            "/usr/bin/env".to_string(),
            format!("SUDO_USER={}", user.name),
            format!("SUDO_UID={}", user.id),
            format!("SUDO_GID={}", user.group),
        ];
        arguments.splice(at..at, names.map(OsString::from));
    }
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_user_before_the_command() {
        let user = User { id: 1000, group: 100, name: "me".to_string() };
        let told = |line: &str| {
            let arguments = line.split(' ').map(OsString::from).collect();
            let told = for_user(arguments, &user);
            let told: Vec<_> = told.iter().map(|word| word.to_string_lossy()).collect();
            told.join(" ").replace("/usr/bin/env SUDO_USER=me SUDO_UID=1000 SUDO_GID=100", "ME")
        };
        assert_eq!(told("pacman -S foot"), "ME pacman -S foot");
        assert_eq!(told("-n true"), "-n ME true");
        assert_eq!(told("-kn -- pacman -U x"), "-kn -- ME pacman -U x");
        assert_eq!(told("-u root -E A=b sh"), "-u root -E ME A=b sh");
        assert_eq!(told("-nuroot id"), "-nuroot ME id");
        assert_eq!(told("--user root --preserve-env=A id"), "--user root --preserve-env=A ME id");
        for alone in ["-v", "-k", "-n -l pacman", "-i", "--validate"] {
            assert_eq!(told(alone), alone);
        }
    }

    #[test]
    fn knows_its_own_processes() {
        let own = std::process::id();
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        assert!(comes_from(child.id(), own));
        assert!(!comes_from(own, child.id()));
        assert!(!comes_from(1, own));
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
