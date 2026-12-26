//! The notifications nit shows on your device, from one place: every feature hands its news to
//! `Notifier::send`, which keeps to your settings (`[notifications]` in config.toml), says each
//! thing once however often nit restarts, and says nothing while a nit page is the window you are
//! in. How it reaches the screen is the system's own: on a Mac the menu bar process, which runs
//! from nit's own app (`menubar.rs`), on Linux the desktop's notification service (`notify-send`),
//! and else, for an open tab, the browser's notifications (`LiveEvent::Notify`).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use nit_app::conf::settings::Notifications;
use nit_app::store::Store;
use nit_app::sync::lock;
use nit_app::types::now_ms;

use crate::notes::{allowed, Kind, Note};

/// How long a page's word that it is the focused window holds: a page in front says it again
/// every half minute, so one that was closed without saying so stops counting soon after.
pub const FOCUS_HOLDS: Duration = Duration::from_secs(45);

/// The keys said already, kept in the store so a restart doesn't say them again.
const SAID: &str = "notifications.said";
/// How many keys are kept: the oldest go first.
const KEPT: usize = 500;

/// Marks `key` said in `said` (key → when). True the first time; false when it was said before.
fn first_time(said: &mut BTreeMap<String, i64>, key: &str, now: i64) -> bool {
    if said.contains_key(key) {
        return false;
    }
    said.insert(key.to_owned(), now);
    while said.len() > KEPT {
        let Some(oldest) = said
            .iter()
            .min_by_key(|(_, at)| **at)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        said.remove(&oldest);
    }
    true
}

/// How a notification reaches the screen, and whether it can now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The system shows it.
    Allowed,
    /// The system asks you the first time nit notifies.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "said by a Mac's menu bar process")
    )]
    NotAsked,
    /// You turned nit's notifications off in the system's settings.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "said by a Mac's menu bar process")
    )]
    Denied,
    /// Nothing on this machine shows them (no notification service on Linux): an open tab's
    /// browser notifications stand in.
    Unavailable,
}

impl Reach {
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::NotAsked => "not-asked",
            Self::Denied => "denied",
            Self::Unavailable => "unavailable",
        }
    }

    #[must_use]
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "said by a Mac's menu bar process")
    )]
    pub fn from_word(word: &str) -> Self {
        match word {
            "allowed" => Self::Allowed,
            "not-asked" => Self::NotAsked,
            "denied" => Self::Denied,
            _ => Self::Unavailable,
        }
    }
}

/// Where notifications go to be shown: the system (`system`), and whether an open tab should
/// show them itself (`tabs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub system: bool,
    pub tabs: bool,
}

/// Where a notification goes, given how the system reaches the screen now.
#[must_use]
pub fn route(reach: Reach) -> Route {
    match reach {
        Reach::Allowed | Reach::NotAsked => Route {
            system: true,
            tabs: false,
        },
        Reach::Denied | Reach::Unavailable => Route {
            system: false,
            tabs: true,
        },
    }
}

/// Hands a notification on: to the system, or to the open tabs.
type Deliver = Box<dyn Fn(&Note) + Send + Sync>;

/// The one notifier of nit's server.
pub struct Notifier {
    store: Store,
    focused_until: Mutex<Option<Instant>>,
    reach: Mutex<Reach>,
    /// Hands a notification to the system's route; set by whatever delivers on this platform.
    system: Mutex<Option<Deliver>>,
    /// Hands it to the open tabs.
    tabs: Deliver,
}

/// One read-and-write of what was said at a time, whichever notifier: the store's settings are
/// shared, and two at once would lose one's key.
static SAYING: Mutex<()> = Mutex::new(());

impl Notifier {
    pub fn new(store: Store, tabs: Deliver) -> Self {
        Self {
            store,
            focused_until: Mutex::new(None),
            reach: Mutex::new(Reach::Unavailable),
            system: Mutex::new(None),
            tabs,
        }
    }

    /// The system's route, once there is one, and how it reaches the screen.
    pub fn set_system(&self, deliver: Deliver, reach: Reach) {
        *lock(&self.system) = Some(deliver);
        *lock(&self.reach) = reach;
    }

    /// The system said how it reaches the screen now (the user changed it in its settings).
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "said by a Mac's menu bar process")
    )]
    pub fn set_reach(&self, reach: Reach) {
        *lock(&self.reach) = reach;
    }

    /// No system route any more (the menu bar process went away).
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "said by a Mac's menu bar process")
    )]
    pub fn lose_system(&self) {
        *lock(&self.system) = None;
        *lock(&self.reach) = Reach::Unavailable;
    }

    #[must_use]
    pub fn reach(&self) -> Reach {
        if lock(&self.system).is_none() {
            return Reach::Unavailable;
        }
        *lock(&self.reach)
    }

    /// A page said it is (or isn't) the window in front.
    pub fn set_focused(&self, focused: bool) {
        *lock(&self.focused_until) = focused.then(|| Instant::now() + FOCUS_HOLDS);
    }

    /// Whether a nit page is the window in front now.
    #[must_use]
    pub fn focused(&self) -> bool {
        lock(&self.focused_until).is_some_and(|until| Instant::now() < until)
    }

    /// Shows `note`: when its kind is on, no nit page is in front, and it wasn't said before.
    /// Returns whether it was handed on. A test is shown whatever the rest says.
    /// [`Self::send`] as config.toml's `[notifications]` are set now.
    pub fn send_as_set(&self, note: &Note) -> bool {
        let settings = nit_app::conf::file::ConfigFile::shared()
            .get()
            .config
            .notifications
            .clone();
        self.send(note, &settings)
    }

    pub fn send(&self, note: &Note, settings: &Notifications) -> bool {
        let test = note.kind == Kind::Test;
        if !test && (!allowed(settings, note.kind) || self.focused()) {
            return false;
        }
        if !test && !self.first_time(&note.key) {
            return false;
        }
        let to = route(self.reach());
        if to.system {
            if let Some(deliver) = lock(&self.system).as_ref() {
                deliver(note);
            }
        }
        if to.tabs {
            (self.tabs)(note);
        }
        true
    }

    /// Whether `key` is new, and marks it said: kept in the store, so a restart doesn't say it
    /// again. Without a store that answers, it is said (better twice than never).
    fn first_time(&self, key: &str) -> bool {
        let _one = lock(&SAYING);
        let mut said: BTreeMap<String, i64> =
            serde_json::from_value(self.store.setting(SAID)).unwrap_or_default();
        if !first_time(&mut said, key, now_ms()) {
            return false;
        }
        let _ = self.store.set_setting(SAID, &json!(said));
        true
    }

    /// Marks `keys` said without showing them: a summary that accounted for each was shown.
    pub fn mark_said(&self, keys: &[String]) {
        let _one = lock(&SAYING);
        let mut said: BTreeMap<String, i64> =
            serde_json::from_value(self.store.setting(SAID)).unwrap_or_default();
        let now = now_ms();
        for key in keys {
            first_time(&mut said, key, now);
        }
        let _ = self.store.set_setting(SAID, &json!(said));
    }

    /// Whether `key` was said before, without saying it.
    #[must_use]
    pub fn said(&self, key: &str) -> bool {
        self.store.setting(SAID).get(key).is_some()
    }
}

// ---------- Linux: the desktop's notification service

/// How `notify-send` shows a notification as nit's: nit's name and icon, and, when it can
/// (libnotify 0.7.9 and later), a default action whose click it prints, waiting for it.
#[must_use]
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "Linux's; tested everywhere")
)]
pub fn notify_send_args(note: &Note, icon: &std::path::Path, clicks: bool) -> Vec<String> {
    let mut args = vec![
        "--app-name=nit".to_owned(),
        format!("--icon={}", icon.display()),
    ];
    if clicks {
        args.extend(["--action=default=Open".to_owned(), "--wait".to_owned()]);
    }
    // What follows `--` is never read as an option, whatever it starts with.
    args.extend(["--".to_owned(), note.title.clone(), note.body.clone()]);
    args
}

#[cfg(not(target_os = "macos"))]
use nit_app::env::on_path;

/// Whether there is a session bus for the desktop's notification service to be on. Without one
/// `notify-send` doesn't fail: it waits.
#[cfg(not(target_os = "macos"))]
fn session_bus() -> bool {
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
        || nit_app::env::runtime_dir().is_some_and(|dir| dir.join("bus").exists())
}

/// How long a notification waits for a click before nit stops waiting (it stays shown).
#[cfg(not(target_os = "macos"))]
const CLICK_WAIT: std::time::Duration = std::time::Duration::from_hours(1);

/// Shows nit's notifications through the desktop's notification service (`notify-send`, which
/// speaks its D-Bus interface); a click opens what it names in your browser, through
/// `xdg-open`. Without `notify-send` or a session bus there is no system route: an open tab
/// stands in.
#[cfg(not(target_os = "macos"))]
pub fn desktop(d: &std::sync::Arc<super::Daemon>) {
    let Some(send) = on_path("notify-send").filter(|_| session_bus()) else {
        return;
    };
    let icon = crate::desktop::linux::icon();
    let clicks = std::process::Command::new(&send)
        .arg("--help")
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("--action"));
    let weak = std::sync::Arc::downgrade(d);
    d.notifier.set_system(
        Box::new(move |note: &Note| {
            let args = notify_send_args(note, &icon, clicks);
            let (send, weak, to) = (send.clone(), weak.clone(), note.to.clone());
            tokio::spawn(async move {
                let shown = tokio::process::Command::new(&send)
                    .args(&args)
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .kill_on_drop(true)
                    .output();
                let Ok(Ok(out)) = tokio::time::timeout(CLICK_WAIT, shown).await else {
                    return;
                };
                let clicked = String::from_utf8_lossy(&out.stdout).trim() == "default";
                if let (true, Some(d)) = (clicked, weak.upgrade()) {
                    // Nothing to say it in: a click that opens nothing is all there is.
                    let _ = crate::opener::open_url(&d.link(&to)).await;
                }
            });
        }),
        Reach::Allowed,
    );
}

// ---------- Settings' routes

/// What Settings shows about notifications: whether the system shows nit's, on which system.
pub async fn status(
    axum::extract::State(d): axum::extract::State<std::sync::Arc<super::Daemon>>,
) -> axum::Json<Value> {
    axum::Json(json!({ "os": std::env::consts::OS, "reach": d.notifier.reach().word() }))
}

/// Asks the system whether nit may notify (on a Mac, macOS asks you, once).
pub async fn ask(
    axum::extract::State(d): axum::extract::State<std::sync::Arc<super::Daemon>>,
) -> axum::Json<Value> {
    #[cfg(target_os = "macos")]
    super::menubar::ask_permission();
    axum::Json(json!({ "reach": d.notifier.reach().word() }))
}

/// Shows a notification now, whatever the switches say: Settings' "Send a test".
pub async fn test(
    axum::extract::State(d): axum::extract::State<std::sync::Arc<super::Daemon>>,
) -> axum::Json<Value> {
    let shown = d.notifier.send(
        &Note {
            kind: Kind::Test,
            key: "test".into(),
            title: "nit can notify you".into(),
            body: "This is how a finished co-review, a review request or a newer nit reaches you."
                .into(),
            to: "/settings".into(),
        },
        &Notifications::default(),
    );
    axum::Json(json!({ "shown": shown, "reach": d.notifier.reach().word() }))
}

/// Opens the system's settings for nit's notifications (a Mac's System Settings, at nit).
pub async fn system_settings() -> axum::Json<Value> {
    #[cfg(target_os = "macos")]
    {
        let (id, _) = crate::desktop::mac::identity();
        let _ = tokio::process::Command::new("open")
            .arg(format!(
                "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={id}"
            ))
            .status()
            .await;
    }
    axum::Json(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> &'static str {
        static RUN: std::sync::LazyLock<String> = std::sync::LazyLock::new(nit_app::id::new_token);
        &RUN
    }

    fn on() -> Notifications {
        Notifications::default()
    }

    /// A note whose key is this run's own: the store's settings outlive a test run.
    fn note(kind: Kind, key: &str) -> Note {
        Note {
            kind,
            key: format!("{key}:{}", run()),
            title: "t".into(),
            body: "b".into(),
            to: "/".into(),
        }
    }

    /// A notifier over a store of its own, and what it handed the system and the tabs.
    fn notifier(reach: Reach) -> (Notifier, std::sync::Arc<Mutex<Vec<String>>>) {
        let shown = std::sync::Arc::new(Mutex::new(Vec::new()));
        let (system, tabs) = (shown.clone(), shown.clone());
        let n = Notifier::new(
            Store::open(&format!("notify-test-{}", nit_app::id::new_token())).unwrap(),
            Box::new(move |n: &Note| lock(&tabs).push(format!("tab:{}", n.key))),
        );
        n.set_system(
            Box::new(move |n: &Note| lock(&system).push(format!("system:{}", n.key))),
            reach,
        );
        (n, shown)
    }

    #[test]
    fn a_thing_is_said_once_and_the_oldest_are_let_go_past_the_limit() {
        let mut said = BTreeMap::new();
        assert!(first_time(&mut said, "update:1.7.0", 1));
        assert!(!first_time(&mut said, "update:1.7.0", 2));
        for i in 0..KEPT {
            first_time(&mut said, &format!("k{i}"), 10 + i64::try_from(i).unwrap());
        }
        assert_eq!(said.len(), KEPT);
        assert!(!said.contains_key("update:1.7.0"), "the oldest went first");
    }

    #[test]
    fn it_is_said_once_even_after_a_restart() {
        let store = format!("notify-test-{}", nit_app::id::new_token());
        let update = note(Kind::Update, "update:1.7.0");
        let make = || Notifier::new(Store::open(&store).unwrap(), Box::new(|_: &Note| {}));
        let first = make();
        first.set_system(Box::new(|_: &Note| {}), Reach::Allowed);
        assert!(first.send(&update, &on()));
        // The server restarted: a new notifier over the same store.
        let again = make();
        again.set_system(Box::new(|_: &Note| {}), Reach::Allowed);
        assert!(!again.send(&update, &on()));
        assert!(again.said(&update.key));
    }

    #[test]
    fn nothing_is_shown_while_a_nit_page_is_in_front_and_it_is_not_used_up() {
        let (n, shown) = notifier(Reach::Allowed);
        n.set_focused(true);
        assert!(!n.send(&note(Kind::Ai, "job:1"), &on()));
        assert!(lock(&shown).is_empty());
        // Not said, so it can still be said once you are away: the next news of it is.
        assert!(!n.said(&format!("job:1:{}", run())));
        n.set_focused(false);
        assert!(n.send(&note(Kind::Ai, "job:1"), &on()));
        assert_eq!(*lock(&shown), [format!("system:job:1:{}", run())]);
    }

    #[test]
    fn the_system_shows_it_and_an_open_tab_stands_in_only_when_the_system_cannot() {
        let (n, shown) = notifier(Reach::NotAsked);
        n.send(&note(Kind::Update, "a"), &on());
        n.set_reach(Reach::Denied);
        n.send(&note(Kind::Update, "b"), &on());
        n.lose_system();
        n.send(&note(Kind::Update, "c"), &on());
        let r = run();
        assert_eq!(
            *lock(&shown),
            [
                format!("system:a:{r}"),
                format!("tab:b:{r}"),
                format!("tab:c:{r}")
            ]
        );
        assert_eq!(n.reach(), Reach::Unavailable);
    }

    #[test]
    fn a_test_is_shown_whatever_the_switches_the_focus_and_the_past_say() {
        let (n, shown) = notifier(Reach::Allowed);
        let off = Notifications {
            enabled: false,
            ..on()
        };
        n.set_focused(true);
        assert!(n.send(&note(Kind::Test, "test"), &off));
        assert!(n.send(&note(Kind::Test, "test"), &off));
        assert_eq!(lock(&shown).len(), 2);
    }

    // ---------- what each kind says

    #[test]
    fn on_linux_notify_send_says_it_as_nit_and_waits_for_a_click_when_it_can() {
        let n = Note {
            kind: Kind::Ai,
            key: "ai:j1:done".into(),
            title: "Co-review finished".into(),
            body: "-3 findings".into(),
            to: "/r/abc/".into(),
        };
        let icon = std::path::Path::new("/home/me/.local/share/nit/nit.png");
        assert_eq!(
            notify_send_args(&n, icon, true),
            [
                "--app-name=nit",
                "--icon=/home/me/.local/share/nit/nit.png",
                "--action=default=Open",
                "--wait",
                "--",
                "Co-review finished",
                "-3 findings"
            ]
        );
        // An older notify-send: shown, but a click can't come back.
        let old = notify_send_args(&n, icon, false);
        assert!(!old
            .iter()
            .any(|a| a.starts_with("--action") || a == "--wait"));
        assert_eq!(old.last().map(String::as_str), Some("-3 findings"));
    }
}
