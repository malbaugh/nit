//! The environment variables that say where nit's files are and which nit this is. An empty one
//! counts as unset: `XDG_CONFIG_HOME= nit` is a variable left blank, not a folder.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use crate::store::home;

/// A variable's value, unless it is unset or empty.
#[must_use]
pub fn var(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

/// `$XDG_CONFIG_HOME`, else `~/.config`.
#[must_use]
pub fn config_home() -> PathBuf {
    var("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from)
}

/// `$XDG_DATA_HOME`, else `~/.local/share`.
#[must_use]
pub fn data_home() -> PathBuf {
    var("XDG_DATA_HOME").map_or_else(|| home().join(".local/share"), PathBuf::from)
}

/// The data folder this nit was given (`NIT_DATA_DIR`), when it was given one.
#[must_use]
pub fn own_data_dir() -> Option<PathBuf> {
    var("NIT_DATA_DIR").map(PathBuf::from)
}

/// A second copy of nit, beside yours: one given a data folder of its own or a time to stop
/// when idle, as a test or an agent starts it. It puts up no icon and registers nothing of
/// yours.
#[must_use]
pub fn second_copy() -> bool {
    own_data_dir().is_some() || var("NIT_IDLE_SECS").is_some()
}

/// Whether a switch is on: set to `1`.
fn on(name: &str) -> bool {
    var(name).is_some_and(|v| v == "1")
}

/// `NIT_IDLE_SECS`: how soon an unused review closes and an idle nit stops, for tests.
#[must_use]
pub fn idle_after() -> Option<Duration> {
    let secs = var("NIT_IDLE_SECS")?;
    secs.to_str()?.parse().ok().map(Duration::from_secs)
}

/// `NIT_PORT`: the port to serve on, when one is asked for.
#[must_use]
pub fn port() -> Option<u16> {
    var("NIT_PORT")?.to_str()?.parse().ok()
}

/// `NIT_NO_OPEN=1`: say an address, never open the browser with it.
#[must_use]
pub fn no_open() -> bool {
    on("NIT_NO_OPEN")
}

/// `NIT_MENU_BAR=1`: a second copy puts up its menu bar icon too, to try it.
#[must_use]
pub fn menu_bar() -> bool {
    on("NIT_MENU_BAR")
}

/// `NIT_NO_UPDATE_CHECK=1`: nit never asks whether there is a newer release.
#[must_use]
pub fn no_update_check() -> bool {
    on("NIT_NO_UPDATE_CHECK")
}

/// `NIT_DEBUG=1`: nit says more of what it does.
#[must_use]
pub fn debug() -> bool {
    on("NIT_DEBUG")
}

/// `NIT_REQUIRE_KEY`: a build that asks for a licence key as a release does (any value but `0`).
#[must_use]
pub fn require_key() -> bool {
    var("NIT_REQUIRE_KEY").is_some_and(|v| v != "0")
}

/// `NIT_RELEASES_URL`: where nit's releases are, else nit's own repository.
#[must_use]
pub fn releases_url() -> String {
    var("NIT_RELEASES_URL").map_or_else(
        || format!("https://github.com/{}", crate::REPO),
        |url| url.to_string_lossy().into_owned(),
    )
}

/// `XDG_RUNTIME_DIR`: your folder for sockets and the like, where the system gives you one.
#[must_use]
pub fn runtime_dir() -> Option<PathBuf> {
    var("XDG_RUNTIME_DIR").map(PathBuf::from)
}

/// `NIT_PR`: the pull request an agent's run is for.
#[must_use]
pub fn pr() -> Option<u64> {
    var("NIT_PR")?.to_str()?.parse().ok()
}

/// `NIT_COMMANDS_CHECKOUT`: the command an agent's run checks a pull request out with.
#[must_use]
pub fn commands_checkout() -> Option<String> {
    var("NIT_COMMANDS_CHECKOUT").map(|c| c.to_string_lossy().into_owned())
}

/// The variables that keep a nit apart from yours. A nit started for this one (by nit's Mac
/// app, its desktop entry or the login service) is given them, to reach this nit and not
/// another.
pub const KEPT: [&str; 5] = [
    "NIT_DATA_DIR",
    "NIT_PORT",
    "NIT_KEYCHAIN_DIR",
    "XDG_CONFIG_HOME",
    "NIT_RELEASES_URL",
];

/// Where `program` is on `PATH`, if anywhere ([`nit_lsp::on_path`]).
#[must_use]
pub fn on_path(program: &str) -> Option<std::path::PathBuf> {
    nit_lsp::on_path(program)
}

/// [`KEPT`] as they are set now.
#[must_use]
pub fn kept() -> Vec<(&'static str, String)> {
    KEPT.iter()
        .filter_map(|&k| var(k).map(|v| (k, v.to_string_lossy().into_owned())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_variable_is_unset() {
        // Its own name: no other test reads it.
        std::env::set_var("NIT_ENV_TEST_EMPTY", "");
        assert_eq!(var("NIT_ENV_TEST_EMPTY"), None);
        std::env::set_var("NIT_ENV_TEST_EMPTY", "/x");
        assert_eq!(var("NIT_ENV_TEST_EMPTY"), Some("/x".into()));
    }
}
