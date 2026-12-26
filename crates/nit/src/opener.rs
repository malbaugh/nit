//! Handing something to the system's opener: an address to your browser, a file to your file
//! manager. `open` on a Mac, `xdg-open` elsewhere.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

const OPENER: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

/// What came of asking to open an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    /// Handed to the opener.
    Launched,
    /// Not tried, so the caller says the address instead: told not to (`NIT_NO_OPEN=1`), or in an
    /// SSH session, where a browser would open on the other machine.
    Told,
    /// No opener, or it failed.
    Failed,
}

/// Opens `url` in your browser. An opener still running after two seconds (xdg-open waiting on a
/// browser it started) counts as opened.
pub async fn open_url(url: &str) -> Opened {
    let remote = ["SSH_CONNECTION", "SSH_TTY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());
    if remote || nit_app::env::no_open() {
        return Opened::Told;
    }
    let Ok(mut child) = tokio::process::Command::new(OPENER)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Opened::Failed;
    };
    match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
        Ok(Ok(status)) if status.success() => Opened::Launched,
        Ok(_) => Opened::Failed,
        Err(_) => Opened::Launched,
    }
}

/// Shows `path` in your file manager: selected in its folder on a Mac, its folder opened
/// elsewhere. A folder is opened itself.
///
/// # Errors
/// When the opener can't be started.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    let mut command = std::process::Command::new(OPENER);
    if !path.is_file() {
        command.arg(path);
    } else if cfg!(target_os = "macos") {
        command.arg("-R").arg(path);
    } else {
        command.arg(path.parent().unwrap_or(path));
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}
