//! nit as a desktop application on Linux, as nit's Mac app is (`app_bundle.rs`): listed with your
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

use serde_json::json;

use crate::app::forge_link::ForgeLink;
use nit_app::term::explained;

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
    std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map_or_else(
            || nit_app::store::home().join(".local/share"),
            PathBuf::from,
        )
        .join("applications")
}

/// The entry: nit's name and icon, `nit open-link` for a link at nit's scheme, run with the variables
/// from `env` that keep this nit apart from another (`super::KEPT_ENV`). `None` for a path a
/// desktop entry can't hold (a line break in it).
#[must_use]
pub fn entry(exe: &Path, icon: &Path, env: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut args: Vec<String> = Vec::new();
    let kept: Vec<String> = super::KEPT_ENV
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
        super::scheme()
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

/// Whether the entry is there: the page then offers nit's links (`app_scheme`).
#[must_use]
pub fn installed() -> bool {
    applications().join(file_name()).is_file()
}

/// Where `program` is on the PATH, if anywhere.
#[cfg(not(target_os = "macos"))]
pub(super) fn on_path(program: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(program))
            .find(|p| p.is_file())
    })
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

/// Writes the entry for `exe` when it isn't this one's, and tells the desktop it opens nit's
/// links. Nothing, with no `xdg-mime`.
///
/// # Errors
/// When the entry can't be written, or `xdg-mime` refuses it.
#[cfg(not(target_os = "macos"))]
pub fn ensure(exe: &Path) -> anyhow::Result<()> {
    let Some(mime) = on_path("xdg-mime") else {
        return Ok(());
    };
    let dir = applications();
    let file = dir.join(file_name());
    let text = entry(exe, &icon(), |k| std::env::var(k).ok())
        .ok_or_else(|| anyhow::anyhow!("nit's path has a line break in it"))?;
    if std::fs::read_to_string(&file).is_ok_and(|now| now == text) {
        return Ok(());
    }
    std::fs::create_dir_all(&dir)?;
    // Written beside, then renamed over: the desktop never reads half an entry.
    let next = file.with_extension("desktop.new");
    std::fs::write(&next, text)?;
    std::fs::rename(&next, &file)?;
    let told = std::process::Command::new(mime)
        .args(["default", file_name()])
        .arg(format!("x-scheme-handler/{}", super::scheme()))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    anyhow::ensure!(
        told.success(),
        "xdg-mime didn't make nit the handler of its links"
    );
    refresh(&dir);
    Ok(())
}

/// Tells the desktop its applications folder changed, where it has the tool for it.
#[cfg(not(target_os = "macos"))]
fn refresh(dir: &Path) {
    if let Some(update) = on_path("update-desktop-database") {
        let _ = std::process::Command::new(update)
            .arg(dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Takes the entry away: `nit uninstall`. A link at nit's scheme then opens nothing.
#[cfg(not(target_os = "macos"))]
pub fn remove() {
    let dir = applications();
    if std::fs::remove_file(dir.join(file_name())).is_ok() {
        refresh(&dir);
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
    crate::client::connect_or_start().await?;
    if link.ends_with("://start") {
        return Ok(());
    }
    let link = link
        .strip_prefix("https://")
        .map_or_else(|| link.to_owned(), |rest| format!("/{rest}"));
    let to = ForgeLink::parse(&link).map_or_else(|| "/".to_owned(), |l| l.address());
    let answer = crate::client::ask(&json!({"cmd": "link", "to": to})).await?;
    let Some(url) = answer["url"].as_str() else {
        anyhow::bail!("nit's server gave no address for {to}");
    };
    // Told not to open the browser, as `nit` itself is: said instead.
    if std::env::var("NIT_NO_OPEN").as_deref() == Ok("1") {
        eprintln!("  Not opened: {url}");
        return Ok(());
    }
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let opened = tokio::process::Command::new(program)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success());
    if !opened {
        return Err(explained(
            "nit couldn't open your browser",
            Some(url.to_owned()),
            "Open the address above in your browser.",
        ));
    }
    Ok(())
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
        let scheme = crate::daemon::scheme();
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
