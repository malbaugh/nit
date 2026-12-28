//! nit in every app's Services menu, on a Mac: select a link to a pull request (in Slack, a mail,
//! a page) or copy one, choose Services → Open in nit or press its shortcut, and nit opens the
//! review. nit's app (`mac.rs`) says in its Info.plist that it offers the service ([`entry`]), and
//! its process takes the request (`menubar/notices.rs`): the one beside the server, or one macOS
//! starts for it when nit isn't running, which starts nit first.
//!
//! An app built on Chromium (Slack, Chrome) hands a service only a link's text, not where it goes:
//! a link shown as its address works, and for one shown as words (`acme/shop#7`) the link you
//! copied does.
//!
//! A service's shortcut is the system's own, kept with the `pbs` defaults under the service's name,
//! where System Settings (Keyboard → Keyboard Shortcuts → Services) keeps the one you choose there.
//! nit writes it only when you ask (Settings → Notifications).

use std::process::{Command, Stdio};

use anyhow::Context as _;
use serde_json::Value;

use nit_app::text::escape_markup;

/// The method of nit's app the system calls: `openInNit:userData:error:`.
pub const MESSAGE: &str = "openInNit";
/// The shortcut nit offers: Control-Option-Command-O, as the system writes it.
pub const SHORTCUT: &str = "^~@o";
/// The system's tool for the Services menu: `-update` reads the apps that offer services again.
const PBS: &str = "/System/Library/CoreServices/pbs";
/// Its defaults, where each service's shortcut is kept.
const PBS_DOMAIN: &str = "pbs";

/// The menu item: a build of your own's is another, so trying one never takes the nit you use.
#[must_use]
pub fn title() -> &'static str {
    if cfg!(debug_assertions) {
        "Open in nit (dev)"
    } else {
        "Open in nit"
    }
}

/// The Info.plist's `NSServices`: one item, for text or a link, sent to the app named `port`.
#[must_use]
pub fn entry(port: &str) -> String {
    format!(
        "<key>NSServices</key>\n  <array><dict>\n    \
         <key>NSMenuItem</key><dict><key>default</key><string>{}</string></dict>\n    \
         <key>NSMessage</key><string>{MESSAGE}</string>\n    \
         <key>NSPortName</key><string>{}</string>\n    \
         <key>NSSendTypes</key><array><string>public.url</string><string>public.utf8-plain-text</string></array>\n    \
         <key>NSRequiredContext</key><dict/>\n  \
         </dict></array>",
        escape_markup(title()),
        escape_markup(port),
    )
}

/// The service's name in the `pbs` defaults: the app's identifier, its menu item and its method.
fn key(id: &str) -> String {
    format!("{id} - {} - {MESSAGE}", title())
}

/// The service's shortcut in `NSServicesStatus` (the `pbs` defaults' own), if it has one.
#[must_use]
pub fn shortcut_in(status: &Value, id: &str) -> Option<String> {
    status[key(id)]["key_equivalent"]
        .as_str()
        .filter(|k| !k.is_empty())
        .map(str::to_owned)
}

/// Another service that has `keys` as its shortcut: its menu item.
#[must_use]
pub fn taken_by(status: &Value, id: &str, keys: &str) -> Option<String> {
    let ours = key(id);
    status.as_object()?.iter().find_map(|(name, service)| {
        (*name != ours && service["key_equivalent"] == keys)
            .then(|| name.split(" - ").nth(1).unwrap_or(name).to_owned())
    })
}

/// A shortcut as macOS writes it (`^~@o`) as its menus show it (`⌃⌥⌘O`).
#[must_use]
pub fn spoken(keys: &str) -> String {
    let held = |mark: char, sign: &'static str| if keys.contains(mark) { sign } else { "" };
    let key: String = keys
        .chars()
        .filter(|c| !"^~$@".contains(*c))
        .collect::<String>()
        .to_uppercase();
    format!(
        "{}{}{}{}{key}",
        held('^', "⌃"),
        held('~', "⌥"),
        held('$', "⇧"),
        held('@', "⌘")
    )
}

/// `NSServicesStatus` in `domain` now (the system's is [`PBS_DOMAIN`]'s): `Null` when the defaults
/// have none, or can't be read.
fn status(domain: &str) -> Value {
    let read = || -> anyhow::Result<Value> {
        let exported = Command::new("/usr/bin/defaults")
            .args(["export", domain, "-"])
            .stderr(Stdio::null())
            .output()?;
        anyhow::ensure!(exported.status.success(), "no pbs defaults");
        let mut json = Command::new("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        {
            use std::io::Write as _;
            json.stdin
                .take()
                .context("plutil's input")?
                .write_all(&exported.stdout)?;
        }
        let out = json.wait_with_output()?;
        anyhow::ensure!(
            out.status.success(),
            "plutil couldn't read the pbs defaults"
        );
        Ok(serde_json::from_slice::<Value>(&out.stdout)?["NSServicesStatus"].take())
    };
    read().unwrap_or(Value::Null)
}

/// The service's shortcut, as macOS writes it, if it has one.
#[must_use]
pub fn shortcut(id: &str) -> Option<String> {
    shortcut_in(&status(PBS_DOMAIN), id)
}

/// The service's name as `defaults -dict-add` takes a key: it reads one as a property list's
/// string, where a parenthesis (`Open in nit (dev)`) is only text inside quotes.
fn quoted_key(id: &str) -> String {
    format!("\"{}\"", key(id).replace('\\', "\\\\").replace('"', "\\\""))
}

fn defaults(args: &[&str]) -> anyhow::Result<()> {
    let ran = Command::new("/usr/bin/defaults")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    anyhow::ensure!(ran.success(), "defaults couldn't write the shortcut");
    Ok(())
}

/// The service's settings as System Settings writes them: in the Services menu and the menu a
/// right-click opens, with `keys` (`""` for none).
fn settings(keys: &str) -> String {
    let keys = escape_markup(keys);
    format!(
        "<dict><key>key_equivalent</key><string>{keys}</string>\
         <key>enabled_context_menu</key><true/><key>enabled_services_menu</key><true/>\
         <key>presentation_modes</key><dict><key>ContextMenu</key><true/>\
         <key>ServicesMenu</key><true/></dict></dict>"
    )
}

/// Writes the service's shortcut (`""` for none) into `domain`'s `NSServicesStatus`, beside the
/// other services' there.
fn write(domain: &str, id: &str, keys: &str) -> anyhow::Result<()> {
    defaults(&[
        "write",
        domain,
        "NSServicesStatus",
        "-dict-add",
        &quoted_key(id),
        &settings(keys),
    ])
}

/// Gives the service [`SHORTCUT`], unless another service has it.
///
/// # Errors
/// When another service has the shortcut (said by its name), or the defaults can't be written.
pub fn set_shortcut(id: &str) -> anyhow::Result<()> {
    if let Some(other) = taken_by(&status(PBS_DOMAIN), id, SHORTCUT) {
        anyhow::bail!("{} is already {other}'s shortcut", spoken(SHORTCUT));
    }
    write(PBS_DOMAIN, id, SHORTCUT)?;
    // What System Settings sets with the first shortcut a service is given.
    defaults(&[
        "write",
        PBS_DOMAIN,
        "ServicesShortcutsPresent",
        "-bool",
        "true",
    ])?;
    refresh();
    Ok(())
}

/// Takes the service's shortcut away, if it has one: `nit uninstall`.
pub fn forget(id: &str) {
    if shortcut(id).is_some() {
        let _ = write(PBS_DOMAIN, id, "");
    }
}

/// Tells the Services menu to read the apps again: nit's item shows (or goes) now, not at your
/// next login.
pub fn refresh() {
    for flag in ["-flush", "-update"] {
        let _ = Command::new(PBS)
            .arg(flag)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Opens System Settings at the keyboard's shortcuts, where the service's is changed.
pub fn open_shortcuts() {
    let _ = Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.Keyboard-Settings.extension")
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_app_offers_one_service_for_text_or_a_link() {
        let entry = entry("nit (dev)");
        for wanted in [
            "<key>NSMenuItem</key><dict><key>default</key><string>Open in nit (dev)</string></dict>",
            "<key>NSMessage</key><string>openInNit</string>",
            "<key>NSPortName</key><string>nit (dev)</string>",
            "<string>public.url</string><string>public.utf8-plain-text</string>",
        ] {
            assert!(entry.contains(wanted), "{wanted}");
        }
        assert!(super::entry("a&b").contains("<string>a&amp;b</string>"));
    }

    #[test]
    fn the_shortcut_is_the_one_kept_under_the_services_name() {
        let ours = "com.sidwebworks.nit.dev - Open in nit (dev) - openInNit";
        let status = json!({
            ours: { "key_equivalent": "^~@o", "enabled_services_menu": true },
            "(null) - Make PDF - runWorkflowAsService": { "key_equivalent": "^~@p" },
            "com.apple.Terminal - New Terminal at Folder - newTerminalAtFolder": {},
        });
        let id = "com.sidwebworks.nit.dev";
        assert_eq!(shortcut_in(&status, id), Some("^~@o".into()));
        assert_eq!(shortcut_in(&status, "com.other"), None);
        assert_eq!(
            shortcut_in(&json!({ ours: { "key_equivalent": "" } }), id),
            None
        );
        assert_eq!(shortcut_in(&Value::Null, id), None);
        // nit's own doesn't stand in its way; another service's does, by its name.
        assert_eq!(taken_by(&status, id, "^~@o"), None);
        assert_eq!(taken_by(&status, id, "^~@p"), Some("Make PDF".into()));
        assert_eq!(taken_by(&status, id, "^~@x"), None);
    }

    #[test]
    fn a_shortcut_written_is_read_back_and_leaves_the_other_services_alone() {
        // A domain of the test's own, never the system's.
        let domain = format!("nit-services-test-{}", nit_app::id::new_token());
        let id = "com.sidwebworks.nit.dev";
        defaults(&[
            "write",
            &domain,
            "NSServicesStatus",
            "-dict-add",
            "\"(null) - Make PDF - runWorkflowAsService\"",
            "<dict><key>key_equivalent</key><string>^~@p</string></dict>",
        ])
        .unwrap();
        // The menu item's "(dev)" is read as text, not a property list's array.
        write(&domain, id, SHORTCUT).unwrap();
        let kept = status(&domain);
        assert_eq!(shortcut_in(&kept, id), Some(SHORTCUT.into()));
        assert_eq!(taken_by(&kept, id, "^~@p"), Some("Make PDF".into()));
        write(&domain, id, "").unwrap();
        let kept = status(&domain);
        assert_eq!(shortcut_in(&kept, id), None);
        assert_eq!(
            kept["(null) - Make PDF - runWorkflowAsService"]["key_equivalent"],
            "^~@p"
        );
        // `defaults delete` empties the domain and leaves its file.
        defaults(&["delete", &domain]).unwrap();
        let _ = std::fs::remove_file(
            nit_app::store::home().join(format!("Library/Preferences/{domain}.plist")),
        );
    }

    #[test]
    fn a_shortcut_reads_as_the_menus_show_it() {
        assert_eq!(spoken(SHORTCUT), "⌃⌥⌘O");
        assert_eq!(spoken("@$k"), "⇧⌘K");
        assert_eq!(spoken("^@1"), "⌃⌘1");
    }

    #[test]
    fn the_settings_written_are_a_property_list_the_system_reads() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(
            file.path(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">{}</plist>"#,
                settings(SHORTCUT)
            ),
        )
        .unwrap();
        let lint = Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(file.path())
            .output()
            .unwrap();
        assert!(lint.status.success(), "{lint:?}");
    }
}
