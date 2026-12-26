//! nit as a desktop application on Linux, as nit's Mac app is (`mac.rs`): listed with your
//! applications, and the handler of nit's links (`nit://github.com/acme/shop/pull/7`, read by
//! `app/forge_link.rs`). A desktop entry in your applications folder
//! (`~/.local/share/applications/nit.desktop`) runs `nit open-link <link>`, which starts nit's server
//! when it isn't running and opens the page the link names in your browser.
//!
//! The server writes the entry as it starts, so it follows nit's updates, and tells the desktop
//! (`xdg-mime`) that it opens `nit://`. A nit built from source has one of its own
//! (`nit-dev.desktop`, at `nit-dev://`), so trying a build never takes the links of the nit you
//! use. With no `xdg-mime` there is no desktop to tell, and nothing is written.

#![cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "Linux's; its entry is tested everywhere")
)]

use std::path::{Path, PathBuf};

use crate::app::forge_link::ForgeLink;
use crate::opener::Opened;
use nit_app::error::explained;

/// The entry's file name, which the desktop knows it by.
fn file_name() -> &'static str {
    if cfg!(debug_assertions) {
        "nit-dev.desktop"
    } else {
        "nit.desktop"
    }
}

/// Your applications folder: `$XDG_DATA_HOME/applications`, or `~/.local/share/applications`.
fn applications() -> PathBuf {
    nit_app::env::data_home().join("applications")
}

/// The entry: nit's name and icon, `nit open-link` for a link at nit's scheme, run with the variables
/// from `env` that keep this nit apart from another (`nit_app::env::KEPT`). `None` for a path a
/// desktop entry can't hold (a line break in it).
#[must_use]
pub fn entry(exe: &Path, icon: &Path, env: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut args: Vec<String> = Vec::new();
    let kept: Vec<String> = nit_app::env::KEPT
        .iter()
        .filter_map(|k| env(k).map(|v| format!("{k}={v}")))
        .collect();
    if !kept.is_empty() {
        args.push("env".to_owned());
        args.extend(kept);
    }
    args.push(exe.display().to_string());
    args.push("open-link".to_owned());
    let exec: Vec<String> = args.iter().map(|a| exec_arg(a)).collect::<Option<_>>()?;
    let icon = icon.display().to_string();
    if icon.chars().any(char::is_control) {
        return None;
    }
    let name = if cfg!(debug_assertions) {
        "nit (dev)"
    } else {
        "nit"
    };
    Some(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={name}\n\
         Comment=Keyboard-first local code review\n\
         Exec={} %u\n\
         Icon={}\n\
         Terminal=false\n\
         StartupNotify=false\n\
         Categories=Development;\n\
         MimeType=x-scheme-handler/{};\n",
        exec.join(" "),
        icon.replace('\\', "\\\\"),
        crate::this_nit::scheme()
    ))
}

/// One argument of `Exec`, as the Desktop Entry Specification has it: quoted when it has
/// anything but letters, digits and `/-_.=:,+@`, with `"`, `` ` ``, `$` and `\` escaped inside
/// the quotes; `%` doubled; then every `\` doubled again, as for any value in the file.
fn exec_arg(arg: &str) -> Option<String> {
    if arg.chars().any(char::is_control) {
        return None;
    }
    let arg = arg.replace('%', "%%");
    let plain = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/-_.=:,+@%".contains(c));
    let quoted = if plain {
        arg
    } else {
        let mut q = String::from("\"");
        for c in arg.chars() {
            if "\"`$\\".contains(c) {
                q.push('\\');
            }
            q.push(c);
        }
        q.push('"');
        q
    };
    Some(quoted.replace('\\', "\\\\"))
}

/// What `nit uninstall` says it takes away.
pub const WHAT: &str = "nit's desktop entry, which opens nit's links";

/// Whether the entry is there: the page then offers nit's links (`scheme_if_installed`).
#[must_use]
pub fn installed() -> bool {
    applications().join(file_name()).is_file()
}

/// nit's icon, written into nit's data folder once: beside its notifications, and its entry.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn icon() -> PathBuf {
    const ICON: &[u8] = include_bytes!("../nit.png");
    let icon = nit_app::store::data_dir().join("nit.png");
    if !icon.exists() {
        let _ = std::fs::write(&icon, ICON);
    }
    icon
}

/// Writes the entry for `exe`: before nit's first page is served, which offers nit's links only
/// where the entry is ([`installed`]). Then [`Placed::register`] makes it their handler. `None` with
/// no `xdg-mime`: there is no desktop to tell.
///
/// # Errors
/// When the entry can't be written.
#[cfg(not(target_os = "macos"))]
pub fn place(exe: &Path) -> anyhow::Result<Option<Placed>> {
    let Some(mime) = nit_app::env::on_path("xdg-mime") else {
        return Ok(None);
    };
    let text = entry(exe, &icon(), |k| std::env::var(k).ok())
        .ok_or_else(|| anyhow::anyhow!("nit's path has a line break in it"))?;
    let dir = applications();
    let is_new = write(&dir, &text)?;
    Ok(Some(Placed { mime, dir, is_new }))
}

/// Writes the entry into `dir`; false when it was there as it is.
fn write(dir: &Path, text: &str) -> std::io::Result<bool> {
    let file = dir.join(file_name());
    if std::fs::read_to_string(&file).is_ok_and(|now| now == text) {
        return Ok(false);
    }
    std::fs::create_dir_all(dir)?;
    // Written beside, then renamed over: the desktop never reads half an entry.
    let next = file.with_extension("desktop.new");
    std::fs::write(&next, text)?;
    std::fs::rename(&next, &file)?;
    Ok(true)
}

/// The entry, in your applications folder.
pub struct Placed {
    /// Where `xdg-mime` is.
    mime: PathBuf,
    dir: PathBuf,
    /// It wasn't there, or was another nit's.
    is_new: bool,
}

impl Placed {
    /// Makes the entry what opens nit's links, with `xdg-mime`: for a new one, and again at the
    /// next start where that failed and nothing opens them. An application you chose for them
    /// since stays.
    ///
    /// # Errors
    /// When `xdg-mime` can't be run, or refuses the entry.
    pub fn register(&self) -> anyhow::Result<()> {
        let links = format!("x-scheme-handler/{}", crate::this_nit::scheme());
        let mime = |args: &[&str]| {
            std::process::Command::new(&self.mime)
                .args(args)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
        };
        if !self.is_new {
            let opener = mime(&["query", "default", &links])?;
            if !opener.stdout.trim_ascii().is_empty() {
                return Ok(());
            }
        }
        let told = mime(&["default", file_name(), &links])?;
        anyhow::ensure!(
            told.status.success(),
            "xdg-mime didn't make nit the handler of its links"
        );
        refresh(&self.dir);
        Ok(())
    }
}

/// Tells the desktop its applications folder changed, where it has the tool for it.
fn refresh(dir: &Path) {
    if let Some(update) = nit_app::env::on_path("update-desktop-database") {
        let _ = std::process::Command::new(update)
            .arg(dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Takes the entry away: `nit uninstall`. A link at nit's scheme then opens nothing: the desktop
/// passes over a handler whose entry has gone, and `xdg-mime` has no way to take one back.
#[cfg(not(target_os = "macos"))]
pub fn remove() {
    remove_from(&applications());
}

fn remove_from(dir: &Path) {
    if std::fs::remove_file(dir.join(file_name())).is_ok() {
        refresh(dir);
    }
}

/// `nit open-link <link>`, what the entry runs: starts nit's server when it isn't running, and opens
/// the page `link` names (`nit://github.com/acme/shop/blob/main/x.ts#L3`, or its `https://`
/// address) in your browser, signed in. `nit://start`, from a page whose server stopped, only
/// starts it; anything else opens the Launchpad.
///
/// # Errors
/// Explained, when the server doesn't start or the browser doesn't open.
pub async fn open(link: &str) -> anyhow::Result<()> {
    crate::link::connect_or_start().await?;
    if link.ends_with("://start") {
        return Ok(());
    }
    let link = link
        .strip_prefix("https://")
        .map_or_else(|| link.to_owned(), |rest| format!("/{rest}"));
    let to = ForgeLink::parse(&link).map_or_else(|| "/".to_owned(), |l| l.address());
    let crate::link::Linked { url } =
        crate::link::answered(&crate::link::Request::Link { to: to.clone() }).await?;
    if url.is_empty() {
        anyhow::bail!("nit's server gave no address for {to}");
    }
    let url = url.as_str();
    match crate::opener::open_url(url).await {
        Opened::Launched => Ok(()),
        Opened::Told => {
            eprintln!("  Not opened: {url}");
            Ok(())
        }
        Opened::Failed => Err(explained(
            "nit couldn't open your browser",
            Some(url.to_owned()),
            "Open the address above in your browser.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_opens_nits_links_with_nit_open_link_as_this_nit_runs() {
        let entry = entry(
            Path::new("/home/ada/.local/bin/nit"),
            Path::new("/home/ada/.local/share/nit/nit.png"),
            |k| (k == "NIT_PORT").then(|| "4100".to_owned()),
        )
        .unwrap();
        let scheme = crate::this_nit::scheme();
        for line in [
            "[Desktop Entry]",
            "Type=Application",
            "Exec=env NIT_PORT=4100 /home/ada/.local/bin/nit open-link %u",
            "Icon=/home/ada/.local/share/nit/nit.png",
            &format!("MimeType=x-scheme-handler/{scheme};"),
        ] {
            assert!(entry.lines().any(|l| l == line), "{line} in\n{entry}");
        }
    }

    /// An `xdg-mime` that writes down what it was asked, says `opener` opens nit's links, and ends
    /// with `code`.
    fn fake_mime(dir: &Path, opener: &str, code: i32) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let program = dir.join("xdg-mime");
        let log = dir.join("asked");
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\necho \"$@\" >> '{}'\n[ \"$1\" = query ] && echo '{opener}' && exit 0\nexit {code}\n",
                log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    #[test]
    fn the_entry_is_written_once_and_again_when_nit_moved_and_goes_with_nit() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("share/applications");
        assert!(write(&dir, "Exec=/a/nit").unwrap(), "new");
        assert!(!write(&dir, "Exec=/a/nit").unwrap(), "as it was");
        assert!(write(&dir, "Exec=/b/nit").unwrap(), "nit moved");
        let entry = dir.join(file_name());
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), "Exec=/b/nit");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "no half of one is left beside it"
        );
        remove_from(&dir);
        assert!(!entry.exists());
    }

    #[test]
    fn a_registration_that_failed_is_tried_again_and_an_application_you_chose_stays() {
        let scheme = format!("x-scheme-handler/{}", crate::this_nit::scheme());
        let set = format!("default {} {scheme}", file_name());
        let query = format!("query default {scheme}");
        // Whether the entry is new, what opens the links now, how xdg-mime ends; what it is asked.
        for (is_new, opener, code, asked) in [
            (true, "", 0, vec![&set]),
            (true, "", 4, vec![&set]),
            (false, "", 0, vec![&query, &set]),
            (false, "nit.desktop", 0, vec![&query]),
            (false, "other.desktop", 0, vec![&query]),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let placed = Placed {
                mime: fake_mime(dir.path(), opener, code),
                dir: dir.path().to_owned(),
                is_new,
            };
            assert_eq!(placed.register().is_ok(), code == 0);
            let said = std::fs::read_to_string(dir.path().join("asked")).unwrap();
            assert_eq!(said.lines().collect::<Vec<_>>(), asked, "{opener:?}");
        }
    }

    #[test]
    fn a_path_with_spaces_or_quotes_is_quoted_as_the_specification_says() {
        assert_eq!(exec_arg("/opt/nit").as_deref(), Some("/opt/nit"));
        assert_eq!(
            exec_arg("/My Apps/nit").as_deref(),
            Some(r#""/My Apps/nit""#)
        );
        // `$` and `"` escaped inside the quotes; that `\` doubled again for the file.
        assert_eq!(exec_arg(r#"/a$b"c"#).as_deref(), Some(r#""/a\\$b\\"c""#));
        assert_eq!(exec_arg("/100%").as_deref(), Some("/100%%"));
        assert_eq!(exec_arg("/a\nb"), None);
    }
}
