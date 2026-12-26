//! Moving the settings nit kept in its database into config.toml, once.

use serde_json::json;

use super::file::ConfigFile;
use super::page::{prefs_patch, theme_patch};
use super::schema::{dotted, get_at, undotted};
use super::settings::Config;
use crate::store::Store;
use crate::term;

const MIGRATED: &str = "config.migrated";

/// Moves settings from nit's database into config.toml the first time this nit runs: each one
/// that isn't the default and that the file doesn't already set. The rows stay as a backup, and
/// a move that failed is tried again next time.
pub fn once(file: &ConfigFile, store: &Store) {
    if store.setting(MIGRATED) == json!(true) {
        return;
    }
    let present = file.get().present.clone();
    let mut pairs = prefs_patch(&store.setting("prefs"));
    pairs.extend(theme_patch(&store.setting("theme")));
    if let Some(style) = store
        .setting("layout")
        .get("style")
        .filter(|s| s.is_string())
    {
        pairs.push(("diff.layout", style.clone()));
    }
    let defaults = serde_json::to_value(Config::default()).unwrap_or_default();
    let mut moved = true;
    for (key, v) in pairs {
        let Some(path) = undotted(key) else { continue };
        if present.contains(key) || get_at(&defaults, &path) == Some(&v) {
            continue;
        }
        if let Err(e) = file.set(store, key, &v) {
            term::warn(&format!("couldn't move {key} into config.toml: {e}"));
            moved = false;
        }
    }
    if moved {
        let _ = store.set_setting(MIGRATED, &json!(true));
    }
}

/// Moves one repository's language servers from the database into `[repo."…"]`, once.
pub fn repo(file: &ConfigFile, store: &Store, row: &str, repo: &str) {
    let done = format!("{MIGRATED}.{row}");
    if store.setting(&done) == json!(true) {
        return;
    }
    let on: Vec<String> = serde_json::from_value(store.setting(row)).unwrap_or_default();
    let key = dotted(&["repo".into(), repo.into(), "language-servers".into()]);
    if !on.is_empty() && !file.get().present.contains(&key) {
        if let Err(e) = file.set(store, &key, &json!(on)) {
            term::warn(&format!("couldn't move {key} into config.toml: {e}"));
            return;
        }
    }
    let _ = store.set_setting(&done, &json!(true));
}
