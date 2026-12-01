//! Files that decide what Woop runs or offers: opened without waiting, and
//! on Unix only if nobody else could have changed them (ADR 0051).

use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

/// Opening with this does not wait for the other end of a pipe.
#[cfg(all(
    unix,
    any(target_os = "macos", target_os = "ios", target_os = "freebsd")
))]
const O_NONBLOCK: i32 = 0x4;
#[cfg(all(
    target_os = "linux",
    any(
        target_arch = "x86_64",
        target_arch = "x86",
        target_arch = "aarch64",
        target_arch = "arm",
        target_arch = "riscv64"
    )
))]
const O_NONBLOCK: i32 = 0o4000;
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")),
    not(all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "aarch64",
            target_arch = "arm",
            target_arch = "riscv64"
        )
    ))
))]
const O_NONBLOCK: i32 = 0;

/// Opens the regular file at `path` for reading. Never waits: a pipe or a
/// device, also one put there a moment ago, is refused.
pub fn open_regular(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(O_NONBLOCK);
    }
    // Opening a device can act; the open file is looked at again.
    if !std::fs::metadata(path)?.is_file() {
        return Err(not_regular());
    }
    let file = options.open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(not_regular())
    }
}

fn not_regular() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "not a regular file")
}

/// Whether only the user (or the system's administrator) could have changed
/// the file at `path`, opened as `metadata` says: it and every directory
/// above it, with links followed and as it is written, belong to one of
/// them, and no one else can write them.
#[cfg(unix)]
pub fn only_the_user_writes(path: &Path, metadata: &Metadata) -> bool {
    is_private_file(metadata) && first_shared_directory(path).is_none()
}

/// Elsewhere, files in the user's profile are private to the user.
#[cfg(not(unix))]
pub fn only_the_user_writes(_path: &Path, _metadata: &Metadata) -> bool {
    true
}

/// Whether a file belongs to the user and others cannot write it.
#[cfg(unix)]
pub(crate) fn is_private_file(metadata: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    belongs(metadata.uid()) && metadata.mode() & 0o022 == 0
}

/// The first directory on the way to `path` that others could change, or
/// that could not be looked at: those it is written with, those that each
/// link on the way leads through, and where it is. One that is not there
/// holds nothing.
#[cfg(unix)]
pub(crate) fn first_shared_directory(path: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    // Looked at without following: each is where a link before it led.
    let shared = |directory: &Path| match std::fs::symlink_metadata(directory) {
        Ok(metadata) => {
            let mode = metadata.mode();
            let owned = belongs(metadata.uid()) || Some(metadata.uid()) == unmapped();
            // With the sticky bit, others cannot replace what is the user's.
            !owned || mode & 0o022 != 0 && mode & 0o1000 == 0
        }
        Err(error) => error.kind() != io::ErrorKind::NotFound,
    };
    match directories_to(path) {
        Some(directories) => directories.into_iter().find(|directory| shared(directory)),
        None => path.parent().map(Path::to_owned),
    }
}

/// Every directory looked into to reach `path`, following its links one by
/// one. `None` if it is not absolute, has too many links, or one cannot be
/// read.
#[cfg(unix)]
fn directories_to(path: &Path) -> Option<Vec<PathBuf>> {
    use std::path::Component;
    /// Most links followed, and parts of paths looked at.
    const MOST: usize = 1_000;
    if !path.is_absolute() {
        return None;
    }
    let parts = |path: &Path| -> Vec<PathBuf> {
        let parts = path.components().rev();
        parts.map(|part| PathBuf::from(part.as_os_str())).collect()
    };
    // The next part is the last one.
    let mut left = parts(path);
    let mut place = PathBuf::from("/");
    let mut directories = Vec::new();
    for _ in 0..MOST {
        let Some(part) = left.pop() else {
            return Some(directories);
        };
        match part.components().next() {
            Some(Component::RootDir) => place = PathBuf::from("/"),
            // What is before it was followed already.
            Some(Component::ParentDir) => {
                place.pop();
            }
            Some(Component::Normal(name)) => {
                directories.push(place.clone());
                match std::fs::read_link(place.join(name)) {
                    Ok(target) => left.extend(parts(&target)),
                    // Not a link, or not there.
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::InvalidInput | io::ErrorKind::NotFound
                        ) =>
                    {
                        place.push(name);
                    }
                    Err(_) => return None,
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether `owner` is the user, or the administrator, who can change
/// anything.
#[cfg(unix)]
fn belongs(owner: u32) -> bool {
    owner == 0 || user() == Some(owner)
}

/// Who owns what belongs to users this program cannot see. In a container
/// without privileges the system's own directories are theirs: the
/// administrator of the machine, outside of it, cannot be told from others.
#[cfg(unix)]
fn unmapped() -> Option<u32> {
    static OWNER: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *OWNER.get_or_init(|| {
        let map = std::fs::read_to_string("/proc/self/uid_map").ok()?;
        let owner = std::fs::read_to_string("/proc/sys/kernel/overflowuid").ok()?;
        hides_users(&map).then(|| owner.trim().parse().ok())?
    })
}

/// Whether a map of users leaves some out.
#[cfg(unix)]
fn hides_users(map: &str) -> bool {
    let whole = ["0", "0", "4294967295"];
    !map.split_whitespace().eq(whole)
}

/// The user this program runs as.
#[cfg(unix)]
fn user() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    static USER: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    let of = |path: &Path| std::fs::metadata(path).ok().map(|metadata| metadata.uid());
    *USER.get_or_init(|| {
        // The system says it on Linux; elsewhere, whose the home is.
        of(Path::new("/proc/self")).or_else(|| of(Path::new(&std::env::var_os("HOME")?)))
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("woop-trust-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).expect("create");
        for part in ["", "a", "a/b"] {
            chmod(&dir.join(part), 0o700);
        }
        dir
    }

    fn chmod(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
    }

    fn private(path: &Path) -> bool {
        let file = open_regular(path).expect("open");
        only_the_user_writes(path, &file.metadata().expect("metadata"))
    }

    #[test]
    fn a_file_others_could_change_is_not_private() {
        let dir = scratch("modes");
        let file = dir.join("a/b/file");
        std::fs::write(&file, "x").expect("write");
        chmod(&file, 0o600);
        assert!(private(&file));
        // Itself, or any directory above it.
        for (part, good) in [("a/b/file", 0o600), ("a/b", 0o700), ("a", 0o700)] {
            for mode in [0o770, 0o707] {
                chmod(&dir.join(part), mode);
                assert!(!private(&file), "{part} {mode:o}");
                chmod(&dir.join(part), good);
            }
        }
        // As in the directory of temporary files.
        chmod(&dir.join("a"), 0o1777);
        assert!(private(&file));
        // Others' files: those of the system are the administrator's.
        assert!(belongs(0) && !belongs(u32::MAX - 7));
    }

    #[test]
    fn where_a_link_leads_counts_too() {
        let dir = scratch("links");
        std::fs::create_dir(dir.join("shared")).expect("create");
        let real = dir.join("shared/file");
        std::fs::write(&real, "x").expect("write");
        chmod(&real, 0o600);
        let link = dir.join("a/b/file");
        std::os::unix::fs::symlink(&real, &link).expect("link");
        chmod(&dir.join("shared"), 0o700);
        assert!(private(&link));
        chmod(&dir.join("shared"), 0o777);
        assert!(!private(&link));
    }

    #[test]
    fn every_directory_a_chain_of_links_leads_through_counts() {
        let dir = scratch("chain");
        for name in ["shared", "real"] {
            std::fs::create_dir(dir.join(name)).expect("create");
            chmod(&dir.join(name), 0o700);
        }
        let real = dir.join("real/file");
        std::fs::write(&real, "x").expect("write");
        chmod(&real, 0o600);
        // a/link leads to shared/middle, which leads back to a private one.
        let link = |target: &Path, name: &str| {
            std::os::unix::fs::symlink(target, dir.join(name)).expect("link");
        };
        link(Path::new("../real"), "shared/middle");
        link(&dir.join("shared/middle"), "a/link");
        let path = dir.join("a/link/file");
        assert!(private(&path));
        chmod(&dir.join("shared"), 0o777);
        assert!(!private(&path));
        assert_eq!(
            first_shared_directory(&path),
            Some(std::fs::canonicalize(dir.join("shared")).expect("there"))
        );
        // A link to itself leads nowhere.
        link(Path::new("round"), "round");
        assert!(first_shared_directory(&dir.join("round/file")).is_some());
        assert!(first_shared_directory(Path::new("relative/file")).is_some());
    }

    #[test]
    fn a_map_of_users_that_is_whole_hides_none() {
        assert!(!hides_users("         0          0 4294967295\n"));
        for map in [
            "1000 1000 1\n",
            "0 100000 65536\n",
            "0 1000 1\n1 1001 65536",
            "",
        ] {
            assert!(hides_users(map), "{map}");
        }
    }

    #[test]
    fn a_pipe_is_refused_without_waiting() {
        let dir = scratch("pipe");
        let pipe = dir.join("a/b/pipe");
        let made = std::process::Command::new("/usr/bin/mkfifo")
            .arg(&pipe)
            .status()
            .expect("mkfifo");
        assert!(made.success());
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(open_regular(&pipe).is_err()));
        let answer = receiver.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(answer, Ok(true));
        assert!(open_regular(&dir).is_err());
    }
}
