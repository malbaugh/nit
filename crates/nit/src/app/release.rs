//! nit's releases: which is newest, how this nit was installed, and fetching, checking and
//! switching to another version. The commands (`nit update`, `nit status`), the daemon's updater
//! and the notes of what changed all stand on this; it stands on none of them.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::this_nit::VERSION;
use nit_app::error::{explained, NitError};
use nit_app::store::data_dir;
use nit_app::types::now_ms;

// install.sh and scripts/compile.ts spell a release's names by hand: a test below checks they agree.

fn asset_name(os: &str, arch: &str) -> String {
    format!("nit-{os}-{arch}.tar.gz")
}

/// Where releases are listed and downloaded: GitHub, or `NIT_RELEASES_URL` (a stand-in server,
/// for trying an update without publishing one).
fn releases() -> String {
    nit_app::env::releases_url()
}

/// Where a version's asset downloads from; its checksum is beside it at `<url>.sha256`.
pub fn asset_url(version: &str, asset: &str) -> String {
    format!("{}/releases/download/v{version}/{asset}", releases())
}

/// The hash in a .sha256 file, which is "<hash>  <name>" as `shasum -a 256` prints it.
fn sha256_of(file: &str) -> &str {
    file.split_whitespace().next().unwrap_or_default()
}

/// This machine as the release names it (Node's `process.platform` and `process.arch`).
fn platform() -> Option<(&'static str, &'static str)> {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => return None,
    };
    Some((os, arch))
}

/// "1.10.0" > "1.9.2": numbers, not text.
#[must_use]
pub fn newer(version: &str, than: &str) -> bool {
    // As JavaScript's Number does: "" is 0, anything else that isn't a number never compares.
    let parts = |v: &str| -> Vec<f64> {
        v.strip_prefix('v')
            .unwrap_or(v)
            .split('.')
            .map(|p| {
                if p.is_empty() {
                    0.0
                } else {
                    p.parse().unwrap_or(f64::NAN)
                }
            })
            .collect()
    };
    let (mine, theirs) = (parts(version), parts(than));
    for i in 0..3 {
        let at = |v: &[f64]| v.get(i).copied().unwrap_or(0.0);
        match at(&mine).partial_cmp(&at(&theirs)) {
            Some(std::cmp::Ordering::Equal) => {}
            Some(order) => return order == std::cmp::Ordering::Greater,
            None => return false,
        }
    }
    false
}

/// The version in where GitHub redirects /releases/latest: ".../tag/v1.2.3".
fn tag_of(location: &str) -> Option<&str> {
    let tag = location.rsplit_once("/tag/")?.1;
    let tag = tag.strip_prefix('v').unwrap_or(tag);
    (!tag.is_empty() && tag.bytes().all(|b| b.is_ascii_digit() || b == b'.')).then_some(tag)
}

/// The latest release's version, from where GitHub redirects /releases/latest: no API limits.
async fn fetch_latest() -> Option<String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .ok()?;
    let r = client
        .get(format!("{}/releases/latest", releases()))
        .send()
        .await
        .ok()?;
    let location = r.headers().get("location")?.to_str().ok()?;
    tag_of(location).map(str::to_owned)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Latest {
    pub version: String,
    checked_at: i64,
}

/// How long an answer from GitHub stands before nit's server asks again.
pub const HOUR: i64 = 60 * 60 * 1000;

/// Where the last check's answer is kept, for the server and for every `nit` run after it.
fn cache() -> PathBuf {
    data_dir().join("update.json")
}

/// Whether GitHub should be asked again: the last answer is `within` old or older. `within` 0
/// asks now.
fn due(checked_at: i64, now: i64, within: i64) -> bool {
    !(0..within).contains(&(now - checked_at))
}

/// The latest version, asked of GitHub when the last answer is `within` milliseconds old or
/// older. `None` when GitHub can't be reached.
pub async fn latest(within: i64) -> Option<Latest> {
    let cache = cache();
    let cached = std::fs::read_to_string(&cache)
        .ok()
        .and_then(|t| serde_json::from_str::<Latest>(&t).ok());
    if let Some(cached) = cached.filter(|c| !due(c.checked_at, now_ms(), within)) {
        return Some(cached);
    }
    let entry = Latest {
        version: fetch_latest().await?,
        checked_at: now_ms(),
    };
    // Not keeping it only means asking GitHub again the next time.
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(text) = serde_json::to_string(&entry) {
        let _ = std::fs::write(&cache, text);
    }
    Some(entry)
}

/// The newer version in what the last check kept (`cache`), if it is newer than `current`.
fn newer_in(kept: Option<&str>, current: &str) -> Option<String> {
    let kept = serde_json::from_str::<Latest>(kept?).ok()?;
    newer(&kept.version, current).then_some(kept.version)
}

/// A newer nit's version for the line `nit` prints, as the server's last check found it: the
/// server looks every hour, so a run never waits on GitHub. Quiet from source, or turned off.
#[must_use]
pub fn update_notice() -> Option<String> {
    if install().kind == Kind::Source || checks_off() {
        return None;
    }
    newer_in(std::fs::read_to_string(cache()).ok().as_deref(), VERSION)
}

/// Whether update checks are turned off (`NIT_NO_UPDATE_CHECK=1`): no notice, no badge.
#[must_use]
pub fn checks_off() -> bool {
    nit_app::env::no_update_check()
}

/// A newer release's version however nit was installed, asked of GitHub when the last answer is
/// `within` milliseconds old or older (0 asks now). For the page, which shows a nit built from
/// source the command to run instead. With GitHub out of reach, what the last check found stands:
/// an update offered once isn't taken back for want of a connection.
pub async fn newer_release(within: i64) -> Option<String> {
    if checks_off() {
        return None;
    }
    match latest(within).await {
        Some(l) => newer(&l.version, VERSION).then_some(l.version),
        None => newer_in(std::fs::read_to_string(cache()).ok().as_deref(), VERSION),
    }
}

/// How this nit was installed.
#[must_use]
pub fn install_kind() -> Kind {
    install().kind
}

/// What a step of an update from the page has done: `stage`, and `done` of `total` bytes when
/// downloading.
pub type Progress<'a> = &'a (dyn Fn(&str, u64, u64) + Sync);

/// Installs `version` the way `nit update` does, for the page: the release downloaded, checked
/// against its checksum and swapped in, or `brew upgrade`. Returns the binary to start next.
///
/// # Errors
/// Explained; the running nit and its binary are left as they were.
pub async fn update_to(version: &str, progress: Progress<'_>) -> anyhow::Result<PathBuf> {
    let i = install();
    match i.kind {
        Kind::Source => Err(explained(
            "This nit runs from source",
            None,
            "Update it with git pull, then mise build.",
        )),
        Kind::Brew => {
            brew_upgrade(progress).await?;
            Ok(brew_bin(&i.path))
        }
        Kind::Binary => {
            replace_binary(&i.path, version, progress).await?;
            Ok(i.path)
        }
    }
}

/// `brew upgrade`, saying which of its steps it is on as it says so itself: updating its own
/// lists takes a while, and downloading the release from GitHub can take minutes.
async fn brew_upgrade(progress: Progress<'_>) -> anyhow::Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    progress("brew", 0, 0);
    let mut child = tokio::process::Command::new("brew")
        .args(["upgrade", "sidwebworks/tap/nit"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(bool, String)>();
    for (is_err, stream) in [
        (
            false,
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Send + Unpin>),
        ),
        (
            true,
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Send + Unpin>),
        ),
    ] {
        let (Some(stream), tx) = (stream, tx.clone()) else {
            continue;
        };
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx.send((is_err, line));
            }
        });
    }
    drop(tx);
    let (mut errors, mut stage) = (Vec::new(), "brew");
    while let Some((is_err, line)) = rx.recv().await {
        if let Some(next) = brew_stage(&line).filter(|next| *next != stage) {
            stage = next;
            progress(stage, 0, 0);
        }
        if is_err {
            errors.push(line);
        }
    }
    if !child.wait().await?.success() {
        return Err(explained(
            "Homebrew couldn't upgrade nit",
            Some(errors.join("\n").trim().to_owned()),
            "Try it yourself: brew upgrade sidwebworks/tap/nit",
        ));
    }
    Ok(())
}

/// The step of an update a line of Homebrew's says it has reached.
fn brew_stage(line: &str) -> Option<&'static str> {
    let said = line.strip_prefix("==> ")?;
    if said.starts_with("Fetching") || said.starts_with("Downloading") {
        Some("brew-download")
    } else if ["Upgrading", "Pouring", "Installing"]
        .iter()
        .any(|word| said.starts_with(word))
        // "Upgrading 1 outdated package:" comes first, before the download.
        && !said.contains(" outdated ")
    {
        Some("install")
    } else {
        None
    }
}

/// Homebrew's `bin/nit` for a nit in its Cellar: an upgrade puts the new version in a Cellar
/// folder of its own, and `bin/nit` points at it.
#[must_use]
pub fn brew_bin(exe: &Path) -> PathBuf {
    let path = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    let text = path.to_string_lossy();
    text.split_once("/Cellar/").map_or_else(
        || path.clone(),
        |(prefix, _)| Path::new(prefix).join("bin/nit"),
    )
}

/// How this nit was installed, which decides how it updates: Homebrew owns its copy, a release
/// from the install script replaces itself, and a build from source has no release to fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(rename = "InstallKind"))]
pub enum Kind {
    Brew,
    Binary,
    Source,
}

impl Kind {
    /// As the page names it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Brew => "brew",
            Self::Binary => "binary",
            Self::Source => "source",
        }
    }

    /// As `nit status` says it.
    #[must_use]
    pub fn said(self) -> &'static str {
        match self {
            Self::Brew => "Homebrew",
            Self::Binary => "install script",
            Self::Source => "from source",
        }
    }
}

/// This nit: how it was installed, and its binary.
pub struct Install {
    pub kind: Kind,
    pub path: PathBuf,
}

#[must_use]
pub fn install() -> Install {
    let path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("nit"));
    // A debug build is one made from a checkout (cargo run); releases are built --release.
    let kind = if cfg!(debug_assertions) {
        Kind::Source
    } else if std::fs::canonicalize(&path)
        .unwrap_or_else(|_| path.clone())
        .to_string_lossy()
        .contains("/Cellar/nit/")
    {
        Kind::Brew
    } else {
        Kind::Binary
    };
    Install { kind, path }
}

/// A release fetched, checked against its checksum and unpacked beside the nit it replaces, which
/// is untouched until `switch_to`.
pub struct Staged {
    staged: PathBuf,
    path: PathBuf,
}

/// Fetches `version` for a nit that updates itself ([`Kind::Binary`]) and leaves it
/// ready beside the running one, for `switch_to` once nothing would be interrupted.
///
/// # Errors
/// Explained; the running nit and its binary are left as they were.
pub async fn stage(version: &str, progress: Progress<'_>) -> anyhow::Result<Staged> {
    let path = install().path;
    let staged = fetch_staged(&path, version, progress).await?;
    Ok(Staged { staged, path })
}

/// Puts a staged release where nit is, and returns the binary to start next.
///
/// # Errors
/// When the file can't be moved; the running nit's binary is as it was.
pub fn switch_to(release: &Staged) -> anyhow::Result<PathBuf> {
    switch(&release.staged, &release.path)?;
    Ok(release.path.clone())
}

/// Drops a staged release that will not be switched to.
pub fn discard(release: &Staged) {
    let _ = std::fs::remove_file(&release.staged);
}

/// Downloads a release for this machine, checks it against its checksum, and swaps it in.
///
/// # Errors
/// Explained; the binary at `path` is as it was.
pub async fn replace_binary(
    path: &Path,
    version: &str,
    progress: Progress<'_>,
) -> anyhow::Result<()> {
    let staged = fetch_staged(path, version, progress).await?;
    Ok(switch(&staged, path)?)
}

/// Downloads a release for this machine, checks it against its checksum and unpacks it beside
/// `path`: the file `switch` renames over it.
async fn fetch_staged(
    path: &Path,
    version: &str,
    progress: Progress<'_>,
) -> anyhow::Result<PathBuf> {
    let Some((os, arch)) = platform() else {
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        return Err(
            NitError::new(format!("There's no nit build for {os} {arch}"), None, None).into(),
        );
    };
    let asset = asset_name(os, arch);
    let base = asset_url(version, &asset);
    // A server that goes quiet is given up on, before the download as well as during it.
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_default();
    let (tar, sum) = tokio::join!(
        client.get(&base).send(),
        client.get(format!("{base}.sha256")).send()
    );
    let (tar, sum) = (tar?, sum?);
    if !tar.status().is_success() || !sum.status().is_success() {
        let detail = format!("{base} answered {}.", tar.status().as_u16());
        return Err(NitError::new(
            format!("Couldn't download nit {version}"),
            Some(detail),
            None,
        )
        .into());
    }
    let sum = sum.text().await?;
    let bytes = download(tar, progress).await?;
    progress("install", 0, 0);
    stage_in(
        &bytes,
        &sum,
        &asset,
        path,
        &data_dir().join(format!("update-{version}")),
    )
    .await
}

/// A download, read as it arrives so the spinner can say how far along it is. A connection that
/// goes quiet for 30 seconds is given up on, rather than left spinning.
async fn download(mut res: reqwest::Response, progress: Progress<'_>) -> anyhow::Result<Vec<u8>> {
    let total = res.content_length().unwrap_or(0);
    let mut out = Vec::new();
    loop {
        let Ok(chunk) = tokio::time::timeout(Duration::from_secs(30), res.chunk()).await else {
            return Err(explained(
                "The download stalled",
                Some("No data arrived for 30 seconds.".into()),
                "Check your connection and run nit update again.",
            ));
        };
        let Some(chunk) = chunk? else { break };
        out.extend_from_slice(&chunk);
        progress("download", out.len() as u64, total);
    }
    Ok(out)
}

fn sha256_hex(bytes: &[u8]) -> String {
    nit_app::id::hex(&Sha256::digest(bytes))
}

/// Renames a staged nit over the installed one: a running nit keeps its copy, and there is never
/// half a file where nit was.
fn switch(staged: &Path, path: &Path) -> std::io::Result<()> {
    std::fs::rename(staged, path)
}

/// Checks `bytes` (the release's .tar.gz) against `sum` (its .sha256), unpacks it in `dir` and
/// leaves its `nit` beside `path`, as `<path>.new`, ready to run: the file it returns.
async fn stage_in(
    bytes: &[u8],
    sum: &str,
    asset: &str,
    path: &Path,
    dir: &Path,
) -> anyhow::Result<PathBuf> {
    let want = sha256_of(sum);
    let got = sha256_hex(bytes);
    if want != got {
        return Err(explained(
            "The download didn't match its checksum",
            Some(format!("Expected {want}, got {got}.")),
            "Try again; if it keeps happening, report it.",
        ));
    }
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir)?;
    let result = unpack_beside(bytes, asset, path, dir).await;
    let _ = std::fs::remove_dir_all(dir);
    result
}

async fn unpack_beside(
    bytes: &[u8],
    asset: &str,
    path: &Path,
    dir: &Path,
) -> anyhow::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let archive = dir.join(asset);
    std::fs::write(&archive, bytes)?;
    let out = tokio::process::Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(dir)
        .output()
        .await?;
    if !out.status.success() {
        anyhow::bail!(
            "tar couldn't unpack {asset}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    // Beside the old binary, to be renamed over it (`switch`): a failed update never leaves half
    // a file where nit was.
    let mut next = path.as_os_str().to_owned();
    next.push(".new");
    let next = PathBuf::from(next);
    nit_app::clone::copy(&dir.join("nit"), &next)?;
    let mut perms = std::fs::metadata(&next)?.permissions();
    perms.set_mode(perms.mode() | 0o111);
    std::fs::set_permissions(&next, perms)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    use super::*;

    /// A release as the workflow makes it: a .tar.gz holding `nit`, and its .sha256.
    fn release(d: &Path) -> (Vec<u8>, String) {
        let release = d.join("release");
        std::fs::create_dir(&release).unwrap();
        std::fs::write(release.join("nit"), "new nit").unwrap();
        let tgz = d.join("nit.tar.gz");
        assert!(Command::new("tar")
            .arg("-czf")
            .arg(&tgz)
            .arg("-C")
            .arg(&release)
            .arg("nit")
            .status()
            .unwrap()
            .success());
        let bytes = std::fs::read(&tgz).unwrap();
        let sum = format!("{}  nit.tar.gz\n", sha256_hex(&bytes));
        (bytes, sum)
    }

    #[test]
    fn homebrews_own_lines_say_which_step_an_upgrade_is_on() {
        let steps: Vec<_> = [
            "==> Auto-updating Homebrew...",
            "==> Upgrading 1 outdated package:",
            "sidwebworks/tap/nit 1.14.0 -> 1.14.1",
            "==> Fetching downloads for: nit",
            "==> Fetching nit from sidwebworks/tap",
            "==> Upgrading sidwebworks/tap/nit",
            "==> Pouring nit--1.14.1.arm64_tahoe.bottle.tar.gz",
            "🍺  /opt/homebrew/Cellar/nit/1.14.1: 5 files",
        ]
        .iter()
        .map(|line| brew_stage(line))
        .collect();
        assert_eq!(
            steps,
            [
                None,
                None,
                None,
                Some("brew-download"),
                Some("brew-download"),
                Some("install"),
                Some("install"),
                None
            ]
        );
    }

    #[test]
    fn github_is_asked_again_once_the_last_answer_is_older_than_asked_for() {
        assert!(!due(1_000, 1_000 + HOUR - 1, HOUR));
        assert!(due(1_000, 1_000 + HOUR, HOUR));
        // Asked now (the server starting, the About page's check): whatever its age.
        assert!(due(1_000, 1_001, 0));
        // A clock that was set back doesn't keep an old answer for good.
        assert!(due(5_000, 1_000, HOUR));
    }

    #[test]
    fn the_newer_nit_the_last_check_found_is_read_without_asking_again() {
        let found = r#"{"version":"9.0.0","checkedAt":1}"#;
        assert_eq!(newer_in(Some(found), "1.6.1"), Some("9.0.0".to_owned()));
        // The same version, an older one, nothing kept, or a file that isn't the cache: none.
        assert_eq!(
            newer_in(Some(r#"{"version":"1.6.1","checkedAt":1}"#), "1.6.1"),
            None
        );
        assert_eq!(
            newer_in(Some(r#"{"version":"1.5.0","checkedAt":1}"#), "1.6.1"),
            None
        );
        assert_eq!(newer_in(None, "1.6.1"), None);
        assert_eq!(newer_in(Some("not json"), "1.6.1"), None);
    }

    #[tokio::test]
    async fn a_staged_update_leaves_the_running_nit_as_it_was_until_it_is_switched_to() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let (bytes, sum) = release(d);
        let installed = d.join("bin-nit");
        std::fs::write(&installed, "old nit").unwrap();

        let staged = stage_in(&bytes, &sum, "nit.tar.gz", &installed, &d.join("work"))
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&installed).unwrap(), "old nit");
        assert_eq!(std::fs::read_to_string(&staged).unwrap(), "new nit");
        assert_eq!(
            std::fs::metadata(&staged).unwrap().permissions().mode() & 0o111,
            0o111
        );
        assert!(
            !d.join("work").exists(),
            "the unpacked files are cleared away"
        );

        switch(&staged, &installed).unwrap();
        assert_eq!(std::fs::read_to_string(&installed).unwrap(), "new nit");
        assert!(!staged.exists());
    }

    #[tokio::test]
    async fn a_download_that_doesnt_match_its_checksum_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let (bytes, _) = release(d);
        let installed = d.join("bin-nit");
        std::fs::write(&installed, "old nit").unwrap();
        let work = d.join("update-9.9.9");

        let wrong = stage_in(&bytes, "deadbeef  x", "nit.tar.gz", &installed, &work)
            .await
            .unwrap_err();
        assert_eq!(
            wrong.downcast_ref::<NitError>().unwrap().title,
            "The download didn't match its checksum"
        );
        assert_eq!(std::fs::read_to_string(&installed).unwrap(), "old nit");
        assert!(!d.join("bin-nit.new").exists());
        assert!(!work.exists());
    }

    #[test]
    fn versions_compare_as_numbers_with_or_without_a_v() {
        assert!(newer("1.10.0", "1.9.2"));
        assert!(newer("v1.2.0", "1.1.9"));
        assert!(!newer("1.1.0", "1.1.0"));
        assert!(!newer("1.0.9", "1.1.0"));
        assert!(newer("2.0", "1.99.99"));
        assert!(!newer("x.1.0", "1.0.0"));
    }

    #[test]
    fn a_release_is_named_and_found_as_install_sh_expects() {
        assert_eq!(asset_name("darwin", "arm64"), "nit-darwin-arm64.tar.gz");
        assert_eq!(
            asset_url("1.2.1", "nit-linux-x64.tar.gz"),
            "https://github.com/sidwebworks/nit/releases/download/v1.2.1/nit-linux-x64.tar.gz"
        );
        assert_eq!(sha256_of("abc123  nit-darwin-arm64.tar.gz\n"), "abc123");
        assert_eq!(
            tag_of("https://github.com/sidwebworks/nit/releases/tag/v1.3.0"),
            Some("1.3.0")
        );
        assert_eq!(tag_of("https://github.com/sidwebworks/nit/releases"), None);
        assert!(platform().is_some());
    }

    /// What follows `start` in `text`, up to the next `end`.
    fn spelled<'a>(text: &'a str, start: &str, end: char) -> &'a str {
        let from = text.find(start).unwrap_or_else(|| panic!("no {start}")) + start.len();
        let rest = &text[from..];
        &rest[..rest
            .find(end)
            .unwrap_or_else(|| panic!("{start} isn't closed"))]
    }

    #[test]
    fn install_sh_and_compile_ts_spell_a_release_as_nit_update_does() {
        let install = include_str!("../../../../install.sh");
        let compile = include_str!("../../../../scripts/compile.ts");
        let ours = asset_name("darwin", "arm64");
        let theirs = spelled(install, "\nasset=\"", '"');
        assert_eq!(
            theirs.replace("$os", "darwin").replace("$arch", "arm64"),
            ours
        );
        let theirs = spelled(compile, "assetName = (target: Target) => `", '`');
        assert_eq!(theirs.replace("${target}", "darwin-arm64"), ours);
        assert_eq!(spelled(install, "\nrepo=\"", '"'), nit_app::REPO);
        assert_eq!(spelled(compile, "REPO = \"", '"'), nit_app::REPO);
    }
}
