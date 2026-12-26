use super::*;

const DEMO: &str = r#"
return nit.plugin({
	name = "demo",
	version = "1.0.0",
	options = {
		{ key = "team", type = "string", default = "CAR" },
		{ key = "token", type = "secret", label = "API key" },
	},
	commands = {
		{ id = "demo.ok", title = "Works", keys = "g d", when = "review", run = function(ctx)
			local api = require("demo.api")
			ctx:log("info", `{api.hello()}: team {ctx.options.team}, token {tostring(ctx.options.token)}`)
			print("printed", 1)
		end },
		{ id = "demo.offline", title = "Offline", run = function() error(nit.error("offline", "Demo didn't answer")) end },
		{ id = "demo.busy", title = "Busy", run = function()
			error(nit.error("rate_limited", "Slow down", { retry_after = 30 }))
		end },
		{ id = "demo.quiet", title = "Quiet", run = function() error(nit.error("cancelled")) end },
		{ id = "demo.bug", title = "Bug", run = function() local t = nil; return t.field end },
		{ id = "demo.bad-kind", title = "Bad kind", run = function() error(nit.error("nope")) end },
		{ id = "demo.spin", title = "Spin", run = function() while true do end end },
		{ id = "demo.swallow", title = "Swallow", run = function()
			while true do pcall(function() while true do end end) end
		end },
		{ id = "demo.wait", title = "Wait", run = function(ctx) ctx:sleep(60) end },
		{ id = "demo.slow", title = "Slow", run = function(ctx)
			ctx:progress(nil, "Halfway")
			ctx:sleep(0.5)
		end },
		{ id = "demo.open", title = "Open", run = function(ctx) ctx:open_url("https://example.com/a") end },
		{ id = "demo.open-file", title = "Open a file", run = function(ctx) ctx:open_url("file:///etc/passwd") end },
		{ id = "demo.escape", title = "Escape", run = function() return require("other.thing") end },
	},
})
"#;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    plugins: Arc<Plugins>,
    seen: Arc<Mutex<Vec<PluginRun>>>,
    opened: Arc<Mutex<Vec<String>>>,
    printed: Arc<Mutex<Vec<String>>>,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    write(&root, "demo/plugin.lua", DEMO);
    write(
        &root,
        "demo/api.lua",
        "return { hello = function() return 'hello' end }",
    );
    let opened = Arc::new(Mutex::new(vec![]));
    let (o, printed) = (opened.clone(), Arc::new(Mutex::new(vec![])));
    let p = printed.clone();
    let limits = Limits {
        command: Duration::from_millis(300),
        ..Limits::default()
    };
    let plugins = Plugins::new(
        root.clone(),
        limits,
        move |url| o.lock().unwrap().push(url),
        move |line| p.lock().unwrap().push(line.to_string()),
    );
    Fixture {
        _dir: dir,
        root,
        plugins,
        seen: Arc::default(),
        opened,
        printed,
    }
}

fn write(root: &std::path::Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

impl Fixture {
    fn publish(&self) -> Publish {
        let seen = self.seen.clone();
        Arc::new(move |run: &PluginRun| seen.lock().unwrap().push(run.clone()))
    }

    fn start(&self, command: &str) -> PluginRun {
        self.plugins
            .run(command, "r1", None, self.publish())
            .unwrap()
    }

    /// How the run ended, as the page heard it last.
    async fn ended(&self, run: &PluginRun) -> PluginRun {
        for _ in 0..300 {
            let last = self
                .seen
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|r| r.id == run.id)
                .cloned();
            if let Some(r) = last.filter(|r| r.state != PluginRunState::Running) {
                return r;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{} didn't end", run.command);
    }

    async fn run(&self, command: &str) -> PluginRun {
        let run = self.start(command);
        self.ended(&run).await
    }

    fn log(&self) -> Vec<String> {
        self.plugins
            .log_of("demo")
            .unwrap()
            .iter()
            .map(|l| {
                format!(
                    "{} {}: {}",
                    l.level,
                    l.command.as_deref().unwrap_or("-"),
                    l.text
                )
            })
            .collect()
    }
}

fn kind(run: &PluginRun) -> Option<PluginFaultKind> {
    run.fault.as_ref().map(|f| f.kind)
}

#[tokio::test]
async fn the_list_has_each_plugin_and_its_commands() {
    let f = fixture();
    write(
        &f.root,
        "broken/plugin.lua",
        "return nit.plugin({ name = 'broken',, })",
    );
    let list = f.plugins.list();
    assert_eq!(
        list.iter()
            .map(|p| (p.name.as_str(), p.state))
            .collect::<Vec<_>>(),
        [("broken", PluginState::Broken), ("demo", PluginState::On)]
    );
    assert!(list[0]
        .error
        .as_deref()
        .is_some_and(|e| e.starts_with("broken/plugin.lua:1:")));
    let demo = &list[1];
    assert_eq!(
        (demo.label.as_str(), demo.version.as_str()),
        ("Demo", "1.0.0")
    );
    assert_eq!(
        demo.commands[0],
        Command {
            id: "demo.ok".into(),
            title: "Works".into(),
            keys: vec!["g d".into()],
            when: When::Review
        }
    );
}

#[tokio::test]
async fn a_command_runs_with_its_context() {
    let f = fixture();
    let run = f.start("demo.ok");
    assert_eq!(
        (run.state, run.title.as_str(), run.label.as_str()),
        (PluginRunState::Running, "Works", "Demo")
    );
    let ended = f.ended(&run).await;
    assert_eq!((ended.state, ended.fault), (PluginRunState::Done, None));
    let log = f.log();
    assert_eq!(log[0], "info demo.ok: started");
    assert_eq!(
        log[1], "info demo.ok: hello: team CAR, token nil",
        "a secret option never reads as its value"
    );
    assert_eq!(log[2], "info -: printed\t1");
    assert!(log[3].starts_with("info demo.ok: done in "));
}

#[tokio::test]
async fn a_run_joins_the_pages_trace_and_every_line_and_effect_it_has_carries_it() {
    let f = fixture();
    let trace = "4bf92f3577b34da6a3ce929d0e0e4736";
    let run = f
        .plugins
        .run(
            "demo.open",
            "r1",
            Some(&format!("00-{trace}-00f067aa0ba902b7-01")),
            f.publish(),
        )
        .unwrap();
    assert_eq!(run.trace_id, trace);
    f.ended(&run).await;
    let lines = f.plugins.log_of("demo").unwrap();
    let said: Vec<_> = lines
        .iter()
        .map(|l| (l.text.as_str(), l.run.as_deref(), l.trace.as_deref()))
        .collect();
    assert_eq!(said[0], ("started", Some(run.id.as_str()), Some(trace)));
    assert_eq!(
        said[1],
        (
            "opened https://example.com/a",
            Some(run.id.as_str()),
            Some(trace)
        )
    );
    assert!(
        said[2].0.starts_with("done in ") && said[2].2 == Some(trace),
        "{said:?}"
    );

    let other = f.start("demo.ok");
    assert_eq!(
        other.trace_id.len(),
        32,
        "with no traceparent a run starts its own trace"
    );
    assert_ne!(other.trace_id, trace);
    let bad = f.plugins.run(
        "demo.ok",
        "r1",
        Some("00-00000000000000000000000000000000-00f067aa0ba902b7-01"),
        f.publish(),
    );
    assert_ne!(
        bad.unwrap().trace_id,
        "0".repeat(32),
        "an all-zero trace id is invalid in W3C"
    );
}

#[tokio::test]
async fn nit_debug_prints_each_line_with_its_run_and_trace_only_while_it_watches() {
    let f = fixture();
    f.run("demo.open").await;
    assert_eq!(
        *f.printed.lock().unwrap(),
        Vec::<String>::new(),
        "nothing printed until nit --debug asks"
    );

    f.plugins.set_debug(true);
    let trace = "4bf92f3577b34da6a3ce929d0e0e4736";
    let run = f
        .plugins
        .run(
            "demo.open",
            "r1",
            Some(&format!("00-{trace}-00f067aa0ba902b7-01")),
            f.publish(),
        )
        .unwrap();
    f.ended(&run).await;
    let printed = f.printed.lock().unwrap().clone();
    let of = format!(
        "plugin demo info · demo.open · run {} · trace {trace}",
        run.id
    );
    assert_eq!(printed[0], format!("{of} · started"));
    assert_eq!(printed[1], format!("{of} · opened https://example.com/a"));
    f.plugins.debug_line("span Plugins.run");
    assert_eq!(
        f.printed.lock().unwrap().last().unwrap(),
        "span Plugins.run"
    );

    f.plugins.set_debug(false);
    f.plugins.debug_line("unseen");
    assert_ne!(f.printed.lock().unwrap().last().unwrap(), "unseen");
}

#[tokio::test]
async fn a_nit_error_keeps_its_kind_and_isnt_a_crash() {
    let f = fixture();
    for _ in 0..4 {
        let run = f.run("demo.offline").await;
        assert_eq!(
            (run.state, kind(&run)),
            (PluginRunState::Failed, Some(PluginFaultKind::Offline))
        );
        assert_eq!(run.fault.unwrap().message, "Demo didn't answer");
    }
    assert_eq!(
        f.plugins.list()[0].state,
        PluginState::On,
        "being offline isn't the plugin's fault"
    );

    let busy = f.run("demo.busy").await;
    let fault = busy.fault.unwrap();
    assert_eq!(fault.kind, PluginFaultKind::RateLimited);
    let wait = fault.retry_at.unwrap() - now_ms();
    assert!((29_000..=30_000).contains(&wait), "{wait}");

    let quiet = f.run("demo.quiet").await;
    assert_eq!(
        (quiet.state, quiet.fault),
        (PluginRunState::Cancelled, None)
    );

    let bad = f.run("demo.bad-kind").await;
    assert_eq!(kind(&bad), Some(PluginFaultKind::Invalid));
    assert_eq!(
        bad.fault.unwrap().message,
        "nit.error: there's no kind \"nope\""
    );
}

/// `nit.error` takes each fault by the name the page knows it by, and `cancelled`; running too
/// long and being turned off are nit's to say.
#[test]
fn nit_error_takes_the_faults_a_plugin_raises_by_their_names() {
    let fault = |kind| Some(Raised::Fault(kind));
    assert_eq!(raised("not_found"), fault(PluginFaultKind::NotFound));
    assert_eq!(raised("rate_limited"), fault(PluginFaultKind::RateLimited));
    assert_eq!(raised(CANCELLED), Some(Raised::Cancelled));
    assert_eq!(raised("too_long"), None);
    assert_eq!(raised("stopped"), None);
    assert_eq!(fault_kind("nope"), Some(PluginFaultKind::Failed));
}

#[tokio::test]
async fn a_lua_error_is_a_bug_that_says_where() {
    let f = fixture();
    let run = f.run("demo.bug").await;
    assert_eq!(kind(&run), Some(PluginFaultKind::Failed));
    let message = run.fault.unwrap().message;
    assert!(message.starts_with("demo/plugin.lua:20:"), "{message}");
}

#[tokio::test]
async fn three_crashes_in_a_minute_turn_a_plugin_off_until_turned_back_on() {
    let f = fixture();
    assert_eq!(
        kind(&f.run("demo.bug").await),
        Some(PluginFaultKind::Failed)
    );
    assert_eq!(
        kind(&f.run("demo.bug").await),
        Some(PluginFaultKind::Failed)
    );
    let third = f.run("demo.bug").await;
    assert_eq!(kind(&third), Some(PluginFaultKind::Stopped));
    assert_eq!(
        third.fault.unwrap().message,
        "Demo failed 3 times in a minute, so nit turned it off."
    );
    let off = &f.plugins.list()[0];
    assert_eq!(off.state, PluginState::Off);
    assert!(off.off_at.is_some());
    assert_eq!(
        off.error.as_deref(),
        Some("Demo failed 3 times in a minute, so nit turned it off.")
    );

    let refused = f.start("demo.ok");
    assert_eq!(
        (refused.state, kind(&refused)),
        (PluginRunState::Failed, Some(PluginFaultKind::Stopped))
    );

    assert!(f.plugins.turn_on("demo"));
    assert!(!f.plugins.turn_on("demo"), "it's on already");
    assert_eq!(
        (
            f.plugins.list()[0].off_at,
            f.plugins.list()[0].error.clone()
        ),
        (None, None)
    );
    assert_eq!(f.run("demo.ok").await.state, PluginRunState::Done);
    assert!(f
        .log()
        .iter()
        .any(|l| l == "error -: turned off: it failed 3 times in a minute"));
}

#[tokio::test]
async fn a_command_past_its_limit_is_stopped_and_isnt_a_crash() {
    let f = fixture();
    let started = Instant::now();
    let run = f.run("demo.spin").await;
    assert_eq!(kind(&run), Some(PluginFaultKind::TooLong));
    assert_eq!(
        run.fault.unwrap().message,
        "Spin took longer than 0.3 s, so nit stopped it"
    );
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );

    let run = f.run("demo.swallow").await;
    assert_eq!(
        kind(&run),
        Some(PluginFaultKind::TooLong),
        "pcall doesn't keep it going"
    );

    let run = f.run("demo.wait").await;
    assert_eq!(
        kind(&run),
        Some(PluginFaultKind::TooLong),
        "nor does waiting"
    );

    assert_eq!(f.plugins.list()[0].state, PluginState::On);
    assert_eq!(
        f.run("demo.ok").await.state,
        PluginRunState::Done,
        "the VM still works"
    );
}

#[tokio::test]
async fn progress_lifts_the_limit_and_reaches_the_page() {
    let f = fixture();
    let run = f.run("demo.slow").await;
    assert_eq!(run.state, PluginRunState::Done);
    let said: Vec<_> = f
        .seen
        .lock()
        .unwrap()
        .iter()
        .filter_map(|r| r.progress.clone())
        .collect();
    assert_eq!(said, ["Halfway"]);
}

#[tokio::test]
async fn closing_the_review_cancels_its_commands() {
    let f = fixture();
    let run = f.start("demo.wait");
    tokio::time::sleep(Duration::from_millis(50)).await;
    f.plugins.cancel_review("another");
    f.plugins.cancel_review("r1");
    let ended = f.ended(&run).await;
    assert_eq!(
        (ended.state, ended.fault),
        (PluginRunState::Cancelled, None)
    );
}

#[tokio::test]
async fn open_url_opens_web_addresses_only() {
    let f = fixture();
    assert_eq!(f.run("demo.open").await.state, PluginRunState::Done);
    let refused = f.run("demo.open-file").await;
    assert_eq!(kind(&refused), Some(PluginFaultKind::Invalid));
    assert_eq!(
        refused.fault.unwrap().message,
        "ctx:open_url opens web addresses only, not \"file:///etc/passwd\""
    );
    assert_eq!(*f.opened.lock().unwrap(), ["https://example.com/a"]);
}

#[tokio::test]
async fn a_plugin_requires_only_its_own_files() {
    let f = fixture();
    let run = f.run("demo.escape").await;
    let message = run.fault.unwrap().message;
    assert!(
        message.contains("a plugin can only require its own files, like \"demo.api\""),
        "{message}"
    );
}

#[tokio::test]
async fn an_edited_plugin_is_read_and_loaded_again() {
    let f = fixture();
    assert_eq!(f.run("demo.ok").await.state, PluginRunState::Done);
    write(
        &f.root,
        "demo/plugin.lua",
        &DEMO.replace("title = \"Works\"", "title = \"Works now\""),
    );
    let run = f.run("demo.ok").await;
    assert_eq!(run.title, "Works now");
    assert_eq!(f.plugins.list()[0].commands[0].title, "Works now");
}

#[tokio::test]
async fn a_command_that_isnt_there_is_refused() {
    let f = fixture();
    let missing = f.plugins.run("demo.nope", "r1", None, f.publish()).err();
    assert_eq!(
        missing,
        Some(NoCommand("there's no plugin command \"demo.nope\"".into()))
    );
    assert!(f
        .plugins
        .run("ghost.open", "r1", None, f.publish())
        .is_err());
}

#[tokio::test]
async fn a_plugin_adds_scanners_with_their_commands_and_a_wrong_one_is_left_out_saying_why() {
    let f = fixture();
    write(
        &f.root,
        "acme/plugin.lua",
        r#"return nit.plugin({
	name = "acme",
	scanners = {
		{ id = "acme.rules", name = "Acme rules", command = { "acme-scan", "--sarif", "." } },
		{ id = "other.rules", name = "Theirs", command = { "x" } },
		{ id = "acme.empty", name = "Empty" },
		{ id = "acme.rules", name = "Again", command = { "y" } },
	},
})"#,
    );
    assert_eq!(
        f.plugins.scanners(),
        [Scanner {
            id: "acme.rules".into(),
            name: "Acme rules".into(),
            command: vec!["acme-scan".into(), "--sarif".into(), ".".into()],
        }]
    );
    let acme = f
        .plugins
        .list()
        .into_iter()
        .find(|p| p.name == "acme")
        .unwrap();
    assert_eq!(
        acme.problems,
        [
            "scanners[2] is left out: its id \"other.rules\" must start with \"acme.\"",
            "scanners[3] is left out: it has no command: a list of words, like { \"my-scanner\", \"--sarif\" }",
            "acme.rules is declared twice: the second is left out",
        ]
    );
}

#[tokio::test]
async fn a_plugin_your_config_turns_off_is_listed_but_its_commands_dont_run() {
    let f = fixture();
    write(
        &f.root,
        "broken/plugin.lua",
        "return nit.plugin({ name = 'broken',, })",
    );
    f.plugins.follow(|name| name != "demo" && name != "broken");
    let list = f.plugins.list();
    assert_eq!(
        list.iter()
            .map(|p| (p.name.as_str(), p.state, p.error.is_some()))
            .collect::<Vec<_>>(),
        [
            ("broken", PluginState::Disabled, true),
            ("demo", PluginState::Disabled, false)
        ]
    );
    assert!(
        !list[1].commands.is_empty(),
        "its commands are still listed"
    );
    let refused = f
        .plugins
        .run("demo.ok", "r1", None, f.publish())
        .unwrap_err();
    assert_eq!(refused.0, "Demo is turned off in your settings");
}

#[tokio::test]
async fn a_plugins_folder_and_source_are_found_by_its_name_only() {
    let f = fixture();
    write(
        &f.root,
        "broken/plugin.lua",
        "return nit.plugin({\n\tname = 'broken',,\n})",
    );
    assert_eq!(f.plugins.folder_of("demo"), Some(f.root.join("demo")));
    for outside in ["", ".", "..", "../demo", "demo/..", ".hidden", "missing"] {
        assert_eq!(f.plugins.folder_of(outside), None, "{outside:?}");
    }
    assert_eq!(
        f.plugins.source_of("demo"),
        Some((f.root.join("demo/plugin.lua"), 1))
    );
    assert_eq!(
        f.plugins.source_of("broken"),
        Some((f.root.join("broken/plugin.lua"), 2)),
        "at its error's line"
    );
}
