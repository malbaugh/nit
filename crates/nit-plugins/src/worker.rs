//! A plugin's own thread and VM. A Luau VM can't move between threads, so each loaded plugin gets
//! one thread with a single-threaded runtime, and its commands arrive over a channel. Commands
//! run as Lua coroutines, so one that waits doesn't hold up the next.

use mlua::{Error, Function, InterruptHandle, Lua, LuaOptions, StdLib, Table, Value, VmState};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, Notify};

use crate::spec::first_line;

const PRELUDE: &str = include_str!("prelude.luau");
/// How long a stopped command may take to end once told; then it's dropped where it stands.
const GRACE: Duration = Duration::from_secs(1);

/// What a worker calls back into: the plugin's log, the opener, a run's progress.
pub(crate) trait Host: Send + Sync + 'static {
    /// `run`: the run whose command logged it; none for `print` and the plugin's own loading.
    fn log(&self, plugin: &str, run: Option<&str>, level: &str, text: &str);
    fn open_url(&self, run: &str, url: &str);
    fn progress(&self, run: &str, text: Option<String>);
}

/// How a command ended, before nit decides what to show.
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Done,
    /// It threw: a `NitError` has its kind, anything else is a bug and has none.
    Threw {
        kind: Option<String>,
        message: String,
        retry_after: Option<f64>,
    },
    Stopped(Reason),
}

impl Outcome {
    /// It threw something that isn't a `NitError`: the plugin's bug, or nit's.
    pub(crate) fn bug(message: impl Into<String>) -> Self {
        Self::Threw {
            kind: None,
            message: message.into(),
            retry_after: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    Cancelled = 1,
    TooLong = 2,
}

/// Stops one command: from the watchdog, when it runs too long, or from nit, when you moved on.
/// Async calls see it at once; Lua code sees it at its next step, through the VM's interrupt.
#[derive(Default)]
pub(crate) struct Stop {
    reason: AtomicU8,
    /// It showed progress, so the time limit no longer applies.
    progressed: AtomicBool,
    notify: Notify,
    interrupt: OnceLock<InterruptHandle>,
}

impl Stop {
    pub(crate) fn stop(&self, reason: Reason) {
        if self
            .reason
            .compare_exchange(0, reason as u8, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            if let Some(h) = self.interrupt.get() {
                h.arm();
            }
            self.notify.notify_waiters();
        }
    }

    pub(crate) fn reason(&self) -> Option<Reason> {
        match self.reason.load(Ordering::SeqCst) {
            1 => Some(Reason::Cancelled),
            2 => Some(Reason::TooLong),
            _ => None,
        }
    }

    async fn stopped(&self) {
        loop {
            let mut wait = pin!(self.notify.notified());
            wait.as_mut().enable();
            if self.reason().is_some() {
                return;
            }
            wait.await;
        }
    }

    /// The VM's interrupt, so a stop reaches Lua code that never waits.
    fn reach(&self, interrupt: &InterruptHandle) {
        let _ = self.interrupt.set(interrupt.clone());
        if self.reason().is_some() {
            interrupt.arm();
        }
    }
}

/// One thread for every deadline: it sleeps until the next, so a command costs nothing until
/// it's late. Checking the clock at every Lua step instead made plugins 5.9× slower.
pub(crate) fn stop_at(at: Instant, stop: &Arc<Stop>) {
    type Due = (Instant, Weak<Stop>);
    static WATCHDOG: OnceLock<Mutex<mpsc::Sender<Due>>> = OnceLock::new();
    let tx = WATCHDOG.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(Instant, Weak<Stop>)>();
        let _ = std::thread::Builder::new()
            .name("nit plugin deadlines".into())
            .spawn(move || {
                let mut due: Vec<(Instant, Weak<Stop>)> = vec![];
                loop {
                    let now = Instant::now();
                    due.retain(|(at, stop)| {
                        if *at > now {
                            return true;
                        }
                        if let Some(stop) = stop.upgrade() {
                            if !stop.progressed.load(Ordering::SeqCst) {
                                stop.stop(Reason::TooLong);
                            }
                        }
                        false
                    });
                    let wait = due
                        .iter()
                        .map(|(at, _)| at.saturating_duration_since(now))
                        .min()
                        .unwrap_or(Duration::from_secs(3600));
                    match rx.recv_timeout(wait) {
                        Ok(item) => due.push(item),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            });
        Mutex::new(tx)
    });
    if let Ok(tx) = tx.lock() {
        let _ = tx.send((at, Arc::downgrade(stop)));
    }
}

pub(crate) struct Job {
    pub command: String,
    pub run: String,
    pub stop: Arc<Stop>,
    pub reply: oneshot::Sender<Outcome>,
}

/// A loaded plugin: send it jobs. Dropping it ends its thread once its commands have ended.
pub(crate) struct Worker {
    jobs: tokio::sync::mpsc::UnboundedSender<Job>,
}

impl Worker {
    pub(crate) fn start(
        dir: PathBuf,
        name: String,
        memory: usize,
        host: Arc<dyn Host>,
    ) -> std::io::Result<Worker> {
        let (jobs, rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::Builder::new()
            .name(format!("nit plugin {name}"))
            .spawn(move || serve(&dir, &name, memory, &host, rx))?;
        Ok(Worker { jobs })
    }

    /// The job back when the thread has gone.
    pub(crate) fn send(&self, job: Job) -> Result<(), Job> {
        self.jobs.send(job).map_err(|e| e.0)
    }
}

/// The VM's commands running now, by their Lua thread, and the stop of each. Key 0 is loading.
type Calls = Rc<RefCell<HashMap<usize, Arc<Stop>>>>;

struct Vm {
    lua: Lua,
    spec: Table,
    run: Function,
    interrupt: InterruptHandle,
    calls: Calls,
}

fn serve(
    dir: &Path,
    name: &str,
    memory: usize,
    host: &Arc<dyn Host>,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<Job>,
) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
    else {
        return; // The jobs' replies drop, and nit says the plugin's thread stopped.
    };
    let local = tokio::task::LocalSet::new();
    local.block_on(&runtime, async move {
        let mut vm: Option<Rc<Vm>> = None;
        while let Some(job) = rx.recv().await {
            // Loaded with the first command, inside its time limit. One that fails to load is
            // tried again with the next: it may have been stopped, not broken.
            if vm.is_none() {
                match load(dir, name, memory, host, &job.stop) {
                    Ok(loaded) => vm = Some(Rc::new(loaded)),
                    Err(why) => {
                        let outcome = match job.stop.reason() {
                            Some(reason) => Outcome::Stopped(reason),
                            None => Outcome::bug(why),
                        };
                        let _ = job.reply.send(outcome);
                        continue;
                    }
                }
            }
            if let Some(vm) = &vm {
                tokio::task::spawn_local(run(vm.clone(), job));
            }
        }
    });
}

fn load(
    dir: &Path,
    name: &str,
    memory: usize,
    host: &Arc<dyn Host>,
    first: &Arc<Stop>,
) -> Result<Vm, String> {
    let calls: Calls = Rc::default();
    let lua = Lua::new_with(StdLib::ALL_SAFE, LuaOptions::new()).map_err(|e| e.to_string())?;
    let interrupt = lua.set_interrupt_oneshot({
        let calls = calls.clone();
        move |lua| interrupted(lua, &calls)
    });
    calls.borrow_mut().insert(0, first.clone());
    first.reach(&interrupt);
    let vm = (|| -> mlua::Result<Vm> {
        lua.set_memory_limit(memory)?;
        install_require(&lua, dir, name)?;
        let raw = raw(&lua, name, host, &calls)?;
        let api: Table = lua.load(PRELUDE).set_name("=prelude").call(raw)?;
        lua.sandbox(true)?;
        let source = std::fs::read_to_string(dir.join("plugin.lua"))
            .map_err(|e| Error::runtime(format!("{name}/plugin.lua can't be read: {e}")))?;
        let spec: Table = lua
            .load(source)
            .set_name(format!("@{name}/plugin.lua"))
            .eval()?;
        Ok(Vm {
            run: api.get("run")?,
            spec,
            lua: lua.clone(),
            interrupt: interrupt.clone(),
            calls: calls.clone(),
        })
    })()
    .map_err(|e| first_line(&e.to_string()));
    calls.borrow_mut().remove(&0);
    vm
}

/// Runs when the interrupt is armed: a stopped command's Lua code errors at its next step. While
/// any is stopped it stays armed, so a plugin that catches the error with pcall is stopped again.
fn interrupted(lua: &Lua, calls: &Calls) -> mlua::Result<VmState> {
    let calls = calls.borrow();
    if !calls.values().any(|s| s.reason().is_some()) {
        return Ok(VmState::Continue);
    }
    if let Some(h) = calls.values().find_map(|s| s.interrupt.get()) {
        h.arm();
    }
    let me = lua.current_thread().to_pointer() as usize;
    match calls.get(&me) {
        Some(stop) if stop.reason().is_none() => Ok(VmState::Continue),
        // Its own call stopped, or code with no call of its own (loading, a coroutine it made).
        _ => Err(Error::runtime("stopped by nit")),
    }
}

async fn run(vm: Rc<Vm>, job: Job) {
    let outcome = match vm.lua.create_thread(vm.run.clone()) {
        Ok(thread) => {
            let key = thread.to_pointer() as usize;
            vm.calls.borrow_mut().insert(key, job.stop.clone());
            job.stop.reach(&vm.interrupt);
            let answer = match thread.into_async::<Table>((
                vm.spec.clone(),
                job.command.as_str(),
                job.run.as_str(),
            )) {
                Ok(call) => drive(&job.stop, call).await,
                Err(e) => Some(Err(e)),
            };
            vm.calls.borrow_mut().remove(&key);
            match (job.stop.reason(), answer) {
                (Some(reason), _) => Outcome::Stopped(reason),
                (None, Some(Ok(t))) => outcome(&t),
                (None, Some(Err(e))) => Outcome::bug(first_line(&e.to_string())),
                (None, None) => Outcome::Stopped(Reason::Cancelled),
            }
        }
        Err(e) => Outcome::bug(e.to_string()),
    };
    let _ = job.reply.send(outcome);
}

/// Drives a command to its end. Once it's stopped it gets a second to end; code that ignores the
/// stop is dropped where it stands.
async fn drive<F: std::future::Future>(stop: &Stop, call: F) -> Option<F::Output> {
    let mut call = pin!(call);
    tokio::select! {
        out = &mut call => Some(out),
        () = stop.stopped() => tokio::time::timeout(GRACE, &mut call).await.ok(),
    }
}

fn outcome(t: &Table) -> Outcome {
    if t.get::<bool>("ok").unwrap_or(false) {
        return Outcome::Done;
    }
    Outcome::Threw {
        kind: t.get::<Option<String>>("kind").ok().flatten(),
        message: t
            .get::<Option<String>>("message")
            .ok()
            .flatten()
            .map_or_default(|m| first_line(&m)),
        retry_after: t
            .get::<Option<f64>>("retry_after")
            .ok()
            .flatten()
            .filter(|s| s.is_finite() && *s >= 0.0),
    }
}

/// The Rust functions the prelude builds the context from.
fn raw(lua: &Lua, name: &str, host: &Arc<dyn Host>, calls: &Calls) -> mlua::Result<Table> {
    let raw = lua.create_table()?;
    raw.set("plugin", name)?;
    raw.set(
        "known_kind",
        lua.create_function(|_, kind: mlua::Value| {
            let known = match kind {
                mlua::Value::String(kind) => kind
                    .to_str()
                    .is_ok_and(|kind| super::raised(&kind).is_some()),
                _ => false,
            };
            Ok(known)
        })?,
    )?;
    let (h, plugin) = (host.clone(), name.to_string());
    raw.set(
        "log",
        lua.create_function(
            move |_, (run, level, text): (Option<String>, String, String)| {
                h.log(&plugin, run.as_deref(), &level, &text);
                Ok(())
            },
        )?,
    )?;
    let h = host.clone();
    raw.set(
        "open_url",
        lua.create_function(move |_, (run, url): (String, String)| {
            let lower = url.to_ascii_lowercase();
            let web = (lower.starts_with("https://") || lower.starts_with("http://"))
                && !url.chars().any(char::is_whitespace);
            if !web {
                return Ok(Some(format!(
                    "ctx:open_url opens web addresses only, not \"{url}\""
                )));
            }
            h.open_url(&run, &url);
            Ok(None)
        })?,
    )?;
    let c = calls.clone();
    raw.set(
        "sleep",
        lua.create_async_function(move |lua, seconds: f64| {
            let stop = c
                .borrow()
                .get(&(lua.current_thread().to_pointer() as usize))
                .cloned();
            async move {
                let wait = Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or(Duration::MAX);
                let Some(stop) = stop else {
                    tokio::time::sleep(wait).await;
                    return Ok(());
                };
                tokio::select! {
                    () = tokio::time::sleep(wait) => Ok(()),
                    () = stop.stopped() => Err(Error::runtime("stopped by nit")),
                }
            }
        })?,
    )?;
    let (h, c) = (host.clone(), calls.clone());
    // `ctx:progress` takes a fraction done, which the page doesn't show yet: only its text is kept.
    raw.set(
        "progress",
        lua.create_function(
            move |lua, (run, _fraction, text): (String, Option<f64>, Option<String>)| {
                if let Some(stop) = c
                    .borrow()
                    .get(&(lua.current_thread().to_pointer() as usize))
                {
                    stop.progressed.store(true, Ordering::SeqCst);
                }
                h.progress(&run, text);
                Ok(())
            },
        )?,
    )?;
    Ok(raw)
}

/// `require("<plugin>.<file>")` loads `<plugin folder>/<file>.lua`, and nothing outside it.
fn install_require(lua: &Lua, dir: &Path, plugin: &str) -> mlua::Result<()> {
    let loaded = lua.create_table()?;
    let (dir, plugin) = (dir.to_path_buf(), plugin.to_string());
    let require = lua.create_function(move |lua, module: String| {
        let cached: Value = loaded.get(module.as_str())?;
        if !cached.is_nil() {
            return Ok(cached);
        }
        let rest = module
            .strip_prefix(&format!("{plugin}."))
            .filter(|r| !r.is_empty() && r.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.'))
            .filter(|r| !r.split('.').any(str::is_empty))
            .ok_or_else(|| {
                Error::runtime(format!(
                    "require(\"{module}\"): a plugin can only require its own files, like \"{plugin}.api\""
                ))
            })?;
        let file = format!("{}.lua", rest.replace('.', "/"));
        let source = std::fs::read_to_string(dir.join(&file))
            .map_err(|_| Error::runtime(format!("require(\"{module}\"): there's no {plugin}/{file}")))?;
        let value: Value = lua.load(source).set_name(format!("@{plugin}/{file}")).eval()?;
        loaded.set(module.as_str(), value.clone())?;
        Ok(value)
    })?;
    lua.globals().set("require", require)
}
