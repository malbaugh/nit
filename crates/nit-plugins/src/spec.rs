//! What a plugin declares, read without loading it: `plugin.lua` runs in a VM that can do nothing
//! but return its table, so listing plugins never runs their code's effects.

use mlua::{Error, Lua, LuaOptions, StdLib, Table, Value, VmState};
use std::path::Path;
use std::time::{Duration, Instant};

/// Reading a spec stops here: it only builds a table.
const READ_TIME: Duration = Duration::from_millis(50);
const READ_MEMORY: usize = 8 << 20;

/// What nit knows of a plugin before it runs any of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    /// Its folder's name, which the spec repeats.
    pub name: String,
    pub version: String,
    pub description: String,
    pub commands: Vec<Command>,
    /// Security scanners it adds, beside those nit knows.
    pub scanners: Vec<Scanner>,
    /// What's wrong but doesn't stop it: a misspelt field, a command left out.
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "testing", derive(ts_rs::TS), ts(rename = "PluginCommand"))]
pub struct Command {
    /// `linear.open`: the plugin's name, a dot, and the command's own.
    pub id: String,
    pub title: String,
    pub keys: Vec<String>,
    pub when: When,
}

/// A security scanner a plugin adds: a program nit runs in the review's checkout, as it runs
/// the scanners it knows, which prints its findings as SARIF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanner {
    /// `<plugin>.<id>`: the plugin's name, a dot, and the scanner's own.
    pub id: String,
    /// What the page calls it.
    pub name: String,
    /// The program, by name on your PATH or by its full path, then its arguments.
    pub command: Vec<String>,
}

/// Where a command can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "testing", derive(ts_rs::TS), ts(rename = "PluginWhen"))]
pub enum When {
    /// With a review open.
    Review,
    /// Anywhere.
    Global,
}

/// The fields a spec may have. Those after `options` are for what nit doesn't run yet: they're
/// accepted, so a plugin written for later loads now.
const FIELDS: &[&str] = &[
    "name",
    "version",
    "nit",
    "description",
    "commands",
    "scanners",
    "options",
    "permissions",
    "panels",
    "viewers",
    "checks",
    "tools",
    "on",
    "actions",
    "setup",
    "health",
    "depends",
    "exports",
];
const COMMAND_FIELDS: &[&str] = &["id", "title", "keys", "when", "menus", "run"];
const SCANNER_FIELDS: &[&str] = &["id", "name", "command"];
const OPTION_FIELDS: &[&str] = &[
    "key",
    "type",
    "label",
    "hint",
    "default",
    "placeholder",
    "min",
    "max",
    "choices",
    "multiple",
    "folder",
    "get_one",
    "show_if",
];

/// Reads `<dir>/plugin.lua`. An error is why the plugin can't be used at all, with its file and
/// line where Lua gave one.
pub fn read(dir: &Path, source: &str) -> Result<Spec, String> {
    let name = dir
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned());
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8 | StdLib::BIT,
        LuaOptions::new(),
    )
    .map_err(|e| e.to_string())?;
    let table = powerless(&lua)
        .and_then(|()| {
            lua.load(source)
                .set_name(format!("@{name}/plugin.lua"))
                .eval::<Table>()
        })
        .map_err(|e| first_line(&e.to_string()))?;
    gather(&table, &name, source).map_err(|e| first_line(&e.to_string()))
}

/// The VM a spec is read in: `nit.plugin` returns its table, every other `nit.*` explains why it
/// can't be used here, nothing else is reachable, and it stops at 50 ms or 8 MB.
fn powerless(lua: &Lua) -> mlua::Result<()> {
    lua.set_memory_limit(READ_MEMORY)?;
    let nit = lua.create_table()?;
    nit.set("plugin", lua.create_function(|_, t: Table| Ok(t))?)?;
    nit.set(
        "error",
        lua.create_function(|_, (_, message): (Value, String)| Ok(message))?,
    )?;
    // In Lua, so the error says the plugin's line that asked.
    let refuse: Table = lua
        .load(
            r"return { __index = function(_, key)
                error(`nit.{key} can't be used at the top of plugin.lua: nit reads that part without running the plugin. Use it inside a command`, 2)
            end }",
        )
        .set_name("=nit")
        .eval()?;
    nit.set_metatable(Some(refuse))?;
    lua.globals().set("nit", nit)?;
    let require: mlua::Function = lua
        .load(
            r#"return function(name)
                error(`require("{name}") can't be used at the top of plugin.lua: require it inside a command`, 2)
            end"#,
        )
        .set_name("=nit")
        .eval()?;
    lua.globals().set("require", require)?;
    lua.sandbox(true)?;
    let started = Instant::now();
    lua.set_interrupt(move |_| {
        if started.elapsed() > READ_TIME {
            Err(Error::runtime("reading the spec took longer than 50 ms"))
        } else {
            Ok(VmState::Continue)
        }
    });
    Ok(())
}

fn gather(t: &Table, name: &str, source: &str) -> mlua::Result<Spec> {
    let declared: Option<String> = t.get("name")?;
    if declared.as_deref() != Some(name) {
        return Err(Error::runtime(format!(
            "the spec's name is {} but its folder is \"{name}\": they must be the same",
            declared.map_or_else(|| "missing".into(), |d| format!("\"{d}\""))
        )));
    }
    let mut problems = unknown(t, FIELDS, "the spec", source)?;
    let mut commands = vec![];
    if let Some(list) = t.get::<Option<Table>>("commands")? {
        for (i, c) in list.sequence_values::<Table>().enumerate() {
            let c = c?;
            let at = format!("commands[{}]", i + 1);
            problems.extend(unknown(&c, COMMAND_FIELDS, &at, source)?);
            match command(&c, name) {
                Ok(cmd) => commands.push(cmd),
                Err(why) => problems.push(format!("{at} is left out: {why}")),
            }
        }
    }
    let mut scanners: Vec<Scanner> = vec![];
    if let Some(list) = t.get::<Option<Table>>("scanners")? {
        for (i, c) in list.sequence_values::<Table>().enumerate() {
            let c = c?;
            let at = format!("scanners[{}]", i + 1);
            problems.extend(unknown(&c, SCANNER_FIELDS, &at, source)?);
            match scanner(&c, name) {
                Ok(found) if scanners.iter().any(|s| s.id == found.id) => problems.push(format!(
                    "{} is declared twice: the second is left out",
                    found.id
                )),
                Ok(found) => scanners.push(found),
                Err(why) => problems.push(format!("{at} is left out: {why}")),
            }
        }
    }
    if let Some(list) = t.get::<Option<Table>>("options")? {
        for (i, o) in list.sequence_values::<Table>().enumerate() {
            problems.extend(unknown(
                &o?,
                OPTION_FIELDS,
                &format!("options[{}]", i + 1),
                source,
            )?);
        }
    }
    let mut seen = std::collections::HashSet::new();
    commands.retain(|c| {
        let first = seen.insert(c.id.clone());
        if !first {
            problems.push(format!(
                "{} is declared twice: the second is left out",
                c.id
            ));
        }
        first
    });
    Ok(Spec {
        name: name.to_string(),
        version: t.get::<Option<String>>("version")?.unwrap_or_default(),
        description: t.get::<Option<String>>("description")?.unwrap_or_default(),
        commands,
        scanners,
        problems,
    })
}

fn scanner(c: &Table, plugin: &str) -> Result<Scanner, String> {
    let text = |key: &str| {
        c.get::<Option<String>>(key)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
    };
    let id = text("id").ok_or("it has no id")?;
    let own = id
        .strip_prefix(plugin)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| !rest.is_empty());
    if !own {
        return Err(format!("its id \"{id}\" must start with \"{plugin}.\""));
    }
    let name = text("name").ok_or("it has no name")?;
    let command: Vec<String> = match c.get::<Value>("command") {
        Ok(Value::Table(list)) => list
            .sequence_values::<String>()
            .collect::<mlua::Result<_>>()
            .map_err(|_| {
                "its command must be a list of words, like { \"my-scanner\", \"--sarif\" }"
            })?,
        _ => {
            return Err(
                "it has no command: a list of words, like { \"my-scanner\", \"--sarif\" }".into(),
            )
        }
    };
    if command.first().is_none_or(|p| p.trim().is_empty()) {
        return Err("its command is empty".into());
    }
    Ok(Scanner { id, name, command })
}

fn command(c: &Table, plugin: &str) -> Result<Command, String> {
    let text = |key: &str| {
        c.get::<Option<String>>(key)
            .ok()
            .flatten()
            .filter(|s| !s.is_empty())
    };
    let id = text("id").ok_or("it has no id")?;
    let own = id
        .strip_prefix(plugin)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| !rest.is_empty());
    if !own {
        return Err(format!("its id \"{id}\" must start with \"{plugin}.\""));
    }
    let title = text("title").ok_or("it has no title")?;
    if !matches!(c.get::<Value>("run"), Ok(Value::Function(_))) {
        return Err("it has no run function".into());
    }
    let keys = match c.get::<Value>("keys") {
        Ok(Value::String(s)) => vec![s.to_string_lossy()],
        Ok(Value::Table(list)) => list
            .sequence_values::<String>()
            .collect::<mlua::Result<_>>()
            .map_err(|_| "its keys must be text, like \"g l\"")?,
        _ => vec![],
    };
    let when = match text("when").as_deref() {
        None | Some("global") => When::Global,
        Some("review") => When::Review,
        Some(other) => {
            return Err(format!(
                "when = \"{other}\" isn't supported yet: use \"review\" or \"global\""
            ))
        }
    };
    Ok(Command {
        id,
        title,
        keys,
        when,
    })
}

/// A field nit doesn't know, with its line and the name it most likely meant.
fn unknown(t: &Table, known: &[&str], at: &str, source: &str) -> mlua::Result<Vec<String>> {
    let mut out = vec![];
    for pair in t.clone().pairs::<Value, Value>() {
        let (key, _) = pair?;
        let Value::String(key) = key else { continue };
        let key = key.to_string_lossy();
        if known.contains(&key.as_str()) {
            continue;
        }
        let line = line_of(source, &key).map_or_default(|l| format!("line {l}: "));
        let guess = known
            .iter()
            .map(|k| (distance(k, &key), k))
            .filter(|(d, _)| *d <= 2)
            .min()
            .map_or_default(|(_, k)| format!("; did you mean {k}?"));
        out.push(format!("{line}{at} has no {key}{guess}"));
    }
    out.sort();
    Ok(out)
}

/// The first line that assigns `key`, counted from 1.
fn line_of(source: &str, key: &str) -> Option<usize> {
    source
        .lines()
        .position(|l| {
            l.match_indices(key).any(|(i, _)| {
                let before = l[..i]
                    .chars()
                    .last()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                let after = l[i + key.len()..].trim_start();
                before && after.starts_with('=') && !after.starts_with("==")
            })
        })
        .map(|i| i + 1)
}

/// Edits between two short words.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(ca != *cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

/// An error's first line, with the plugin's file and line where only the traceback has them.
pub(crate) fn first_line(s: &str) -> String {
    let first = s
        .lines()
        .next()
        .unwrap_or("")
        .trim_start_matches("runtime error: ")
        .trim_start_matches("syntax error: ");
    if first.contains(".lua:") {
        return first.to_string();
    }
    s.lines()
        .map(str::trim)
        .find(|l| l.contains(".lua:") && !l.contains("prelude"))
        .and_then(|l| {
            let mut parts = l.splitn(3, ':');
            Some(format!("{}:{}: {first}", parts.next()?, parts.next()?))
        })
        .unwrap_or_else(|| first.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, source: &str) -> Result<Spec, String> {
        read(Path::new(name), source)
    }

    #[test]
    fn a_spec_gives_its_commands() {
        let s = spec(
            "linear",
            r#"return nit.plugin({ name = "linear", version = "0.5.0",
                commands = { { id = "linear.open", title = "Open the Linear issue", keys = "g l", when = "review", run = function() end } } })"#,
        )
        .unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(
            s.commands,
            vec![Command {
                id: "linear.open".into(),
                title: "Open the Linear issue".into(),
                keys: vec!["g l".into()],
                when: When::Review
            }]
        );
        assert!(s.problems.is_empty(), "{:?}", s.problems);
    }

    #[test]
    fn a_misspelt_field_is_named_with_its_line_and_a_guess() {
        let s = spec(
            "linear",
            "return nit.plugin({\n  name = \"linear\",\n  comands = {},\n})",
        )
        .unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(
            s.problems,
            vec!["line 3: the spec has no comands; did you mean commands?"]
        );
    }

    #[test]
    fn a_command_that_cant_run_is_left_out_and_said() {
        let s = spec(
            "linear",
            r#"return nit.plugin({ name = "linear", commands = {
                { id = "open", title = "Open", run = function() end },
                { id = "linear.copy", title = "Copy" },
                { id = "linear.file", title = "File", when = "file", run = function() end },
            } })"#,
        )
        .unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(s.commands, vec![]);
        assert_eq!(
            s.problems,
            vec![
                "commands[1] is left out: its id \"open\" must start with \"linear.\"",
                "commands[2] is left out: it has no run function",
                "commands[3] is left out: when = \"file\" isn't supported yet: use \"review\" or \"global\"",
            ]
        );
    }

    #[test]
    fn the_spec_must_be_named_as_its_folder() {
        let e = spec("linear", r#"return nit.plugin({ name = "jira" })"#).err();
        assert_eq!(
            e.as_deref(),
            Some("the spec's name is \"jira\" but its folder is \"linear\": they must be the same")
        );
    }

    #[test]
    fn the_top_of_a_spec_can_do_nothing() {
        let e = spec(
            "linear",
            "nit.open_url('https://x')\nreturn nit.plugin({ name = 'linear' })",
        )
        .err();
        assert!(
            e.as_deref()
                .is_some_and(|e| e.starts_with("linear/plugin.lua:1: nit.open_url can't be used")),
            "{e:?}"
        );
        let e = spec("linear", "while true do end").err();
        assert!(
            e.as_deref()
                .is_some_and(|e| e.contains("longer than 50 ms")),
            "{e:?}"
        );
        let e = spec("linear", "local s = string.rep('x', 1e8)").err();
        assert!(e.as_deref().is_some_and(|e| e.contains("memory")), "{e:?}");
        let e = spec("linear", "return os.execute('ls')").err();
        assert!(e.is_some());
    }

    #[test]
    fn a_syntax_error_says_where() {
        let e = spec("linear", "return nit.plugin({ name = 'linear',, })").err();
        assert!(
            e.as_deref()
                .is_some_and(|e| e.starts_with("linear/plugin.lua:1:")),
            "{e:?}"
        );
    }
}
