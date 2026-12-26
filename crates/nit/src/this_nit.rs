//! Which nit this is and where it is: its version and build, the port and addresses it serves
//! at, the scheme of its links, and its files (lock, socket, log). Everything else in nit stands on
//! this: a client to find the daemon, the daemon to serve, a review to link to itself.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use nit_app::store::data_dir;

/// nit's version, the same as `package.json`'s.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The port the daemon serves on, unless `NIT_PORT` says another or this one is taken.
/// LGTM on a phone keypad, and below the ports a system hands out for outgoing connections.
pub const DEFAULT_PORT: u16 = 5486;

/// nit's address as it prints and opens it: a name of its own under `localhost` where this
/// system knows it, plain `localhost` where it doesn't (`app::hosts`). Signing in happens on
/// this host only. A cookie ignores ports, so one set at plain `localhost` goes to every server
/// there; one at nit's own name goes to nit alone. nit listens on both loopbacks (`127.0.0.1`
/// and `::1`), whichever the name reaches first, and a page opened at another of its names is
/// sent on to here.
#[must_use]
pub fn address(port: u16) -> String {
    format!("http://{}:{port}", crate::app::hosts::host())
}

/// nit's address for a program (an agent, `nit mcp`): the loopback itself, since not every
/// resolver outside a browser knows `*.localhost`. Nothing is signed in here by cookie.
#[must_use]
pub fn loopback(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// A review's page on nit's server; its tools are under it at `mcp/<token>`.
#[must_use]
pub fn review_path(id: &str) -> String {
    format!("/r/{id}/")
}

/// A path and its query as one value in another query.
pub fn in_query(to: &str) -> String {
    to.replace('%', "%25")
        .replace('&', "%26")
        .replace('#', "%23")
        .replace('+', "%2B")
}

/// The daemon's files, all in nit's data folder.
pub struct Files {
    pub lock: PathBuf,
    pub socket: PathBuf,
    pub log: PathBuf,
}

#[must_use]
pub fn files() -> Files {
    let dir = data_dir();
    let mut socket = dir.join("daemon.sock");
    // A socket's path has a short limit (104 bytes on macOS): a long data folder's goes in your
    // runtime folder, or a folder of nit's own in the temporary one, named for it. Both are
    // yours alone: a socket in a folder anyone can write to could be put there by anyone.
    if socket.as_os_str().len() > 100 {
        let hash = Sha256::digest(format!("{}\0", dir.display()).as_bytes());
        let name = format!("nit-{}", nit_app::id::hex(&hash[..6]));
        socket = match nit_app::env::runtime_dir() {
            Some(run) => run.join(format!("{name}.sock")),
            None => std::env::temp_dir().join(name).join("daemon.sock"),
        };
    }
    Files {
        lock: dir.join("daemon.lock"),
        socket,
        log: dir.join("nit.log"),
    }
}

/// The most of a log's end read to find its last lines.
const TAIL_BYTES: u64 = 32 * 1024;

/// The last `n` lines of the log at `path` that say something; empty when there is none.
#[must_use]
pub fn last_lines(path: &Path, n: usize) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let mut end = Vec::new();
    let read = std::fs::File::open(path).and_then(|mut file| {
        let from = file.metadata()?.len().saturating_sub(TAIL_BYTES);
        file.seek(SeekFrom::Start(from))?;
        file.read_to_end(&mut end)
    });
    if read.is_err() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&end);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Whose nit files are: whoever owns nit's data folder.
pub fn owner() -> std::io::Result<u32> {
    use std::os::unix::fs::MetadataExt;
    Ok(std::fs::metadata(data_dir())?.uid())
}

fn not_yours(path: &Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("{} isn't yours alone", path.display()),
    )
}

/// Makes `dir`, the socket's folder, only you can enter; one already there must be yours and
/// closed to everyone else.
pub fn private_dir(dir: &Path, owner: u32) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let m = std::fs::symlink_metadata(dir)?;
    if !m.is_dir() || m.uid() != owner || m.mode() & 0o077 != 0 {
        return Err(not_yours(dir));
    }
    Ok(())
}

/// The daemon's socket, once it is known to be one you made: a client asks nothing of another
/// user's.
///
/// # Errors
/// When there is no socket, or it is someone else's.
pub fn socket() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let socket = files().socket;
    if std::fs::symlink_metadata(&socket)?.uid() != owner()? {
        return Err(not_yours(&socket));
    }
    Ok(socket)
}

/// Which nit this is: its version and when its binary was written, so a client and a daemon
/// from different builds (after `nit update`, or a rebuild from source) know to restart. Read
/// once: a binary replaced while this nit runs doesn't change what this nit is.
#[must_use]
pub fn build() -> String {
    static BUILD: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let written = std::env::current_exe()
            .and_then(std::fs::metadata)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        format!("{VERSION}+{written}")
    });
    BUILD.clone()
}

/// The scheme nit's links are at (`nit://github.com/acme/shop/pull/7`). A build of your own
/// answers to one of its own.
#[must_use]
pub fn scheme() -> &'static str {
    if cfg!(debug_assertions) {
        "nit-dev"
    } else {
        "nit"
    }
}

/// The port the daemon asks for: `NIT_PORT`, else [`DEFAULT_PORT`].
#[must_use]
pub fn preferred_port() -> u16 {
    nit_app::env::port().unwrap_or(DEFAULT_PORT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sockets_folder_is_yours_alone_or_refused() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let tmp = tempfile::tempdir().unwrap();
        let me = std::fs::metadata(tmp.path()).unwrap().uid();
        let dir = tmp.path().join("nit-abc");
        private_dir(&dir, me).unwrap();
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        private_dir(&dir, me).unwrap();
        // One someone else could enter, or someone else's, is not used.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(private_dir(&dir, me).is_err());
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(private_dir(&dir, me + 1).is_err());
    }

    #[test]
    fn a_page_and_its_query_go_whole_into_another_query() {
        assert_eq!(
            in_query("/r/abc/?file=a.ts&view=split#L4"),
            "/r/abc/?file=a.ts%26view=split%23L4"
        );
    }

    #[test]
    fn the_end_of_a_log_is_its_last_lines_and_a_log_that_is_not_there_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("nit.log");
        assert_eq!(last_lines(&log, 40), "");
        let lines: Vec<String> = (0..5_000).map(|n| format!("line {n}")).collect();
        std::fs::write(&log, lines.join("\n\n")).unwrap();
        let end = last_lines(&log, 40);
        assert_eq!(end.lines().count(), 40);
        assert!(end.starts_with("line 4960\n") && end.ends_with("line 4999"));
    }
}
