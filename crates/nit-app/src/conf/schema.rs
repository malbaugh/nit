//! The JSON schema of config.toml, made from `Config`; keys as config.toml writes them; and the
//! checks the schema can't express.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde_json::{json, Value};

use super::settings::{globs, Config};

/// The JSON schema of config.toml, subschemas inline so a key's rules sit under its path.
#[must_use]
pub fn schema() -> &'static Value {
    static SCHEMA: LazyLock<Value> = LazyLock::new(|| {
        let generator = schemars::generate::SchemaSettings::draft2020_12()
            .with(|s| s.inline_subschemas = true)
            .into_generator();
        let mut schema = generator.into_root_schema_for::<Config>().to_value();
        schema["title"] = "nit's config.toml".into();
        schema
    });
    &SCHEMA
}

static VALIDATOR: LazyLock<Option<jsonschema::Validator>> =
    LazyLock::new(|| jsonschema::validator_for(schema()).ok());

/// The schema under `path`, through properties and maps.
pub(super) fn schema_at<'a>(mut node: &'a Value, path: &[String]) -> Option<&'a Value> {
    for seg in path {
        node = node
            .get("properties")
            .and_then(|p| p.get(seg))
            .or_else(|| node.get("additionalProperties").filter(|a| a.is_object()))?;
    }
    Some(node)
}

/// Whether the schema node is a table of further keys, not a value. A table that takes anything
/// (a server's `initialization-options`), or only words (its `extensions`), is one value.
fn is_table(node: &Value) -> bool {
    let words =
        node.get("additionalProperties").and_then(|a| a.get("type")) == Some(&json!("string"));
    node.get("type") == Some(&json!("object"))
        && node.get("additionalProperties") != Some(&json!(true))
        && !words
}

/// Every key the schema defines, in its order; maps (`keys`, `repo`, `language-servers`) aren't expanded.
pub(super) fn fixed_leaves(node: &Value, path: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    let Some(props) = node.get("properties").and_then(Value::as_object) else {
        return;
    };
    for (k, sub) in props {
        path.push(k.clone());
        if sub.get("properties").is_some() {
            fixed_leaves(sub, path, out);
        } else if sub.get("additionalProperties").is_none() {
            out.push(path.clone());
        }
        path.pop();
    }
}

// ---------- keys as text

/// A key path as config.toml writes it: `diff.hide.tests`, `repo."github.com/a/b".language-servers`.
#[must_use]
pub fn dotted(path: &[String]) -> String {
    path.iter()
        .map(|s| {
            if !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                s.clone()
            } else {
                Value::from(s.as_str()).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The other way: `repo."a.b".x` is `["repo", "a.b", "x"]`.
pub(super) fn undotted(key: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = key;
    while !rest.is_empty() {
        let (seg, after) = if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"')?;
            (quoted[..end].to_owned(), &quoted[end + 1..])
        } else {
            let end = rest.find('.').unwrap_or(rest.len());
            (rest[..end].to_owned(), &rest[end..])
        };
        if seg.is_empty() {
            return None;
        }
        out.push(seg);
        rest = match after.strip_prefix('.') {
            Some(r) if !r.is_empty() => r,
            None if after.is_empty() => after,
            _ => return None,
        };
    }
    (!out.is_empty()).then_some(out)
}

pub(super) fn get_at<'a>(mut v: &'a Value, path: &[String]) -> Option<&'a Value> {
    for seg in path {
        v = v.get(seg)?;
    }
    Some(v)
}

pub(super) fn set_at(v: &mut Value, path: &[String], value: Value) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut node = v;
    for seg in parents {
        if !node.get(seg).is_some_and(Value::is_object) {
            node[seg.as_str()] = json!({});
        }
        node = &mut node[seg.as_str()];
    }
    node[last.as_str()] = value;
}

pub(super) fn remove_at(v: &mut Value, path: &[String]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut node = v;
    for seg in parents {
        let Some(next) = node.get_mut(seg) else {
            return;
        };
        node = next;
    }
    if let Some(map) = node.as_object_mut() {
        map.remove(last);
    }
}

// ---------- checks beyond the schema

/// The page's action ids, as its test writes them beside the list (`actions.test.ts`), so the two
/// can't drift. A file that doesn't read leaves no action to bind, which the tests catch first.
pub(super) static ACTIONS: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    static WRITTEN: &str = include_str!("../../../../web/modules/commands/actions.json");
    serde_json::from_str::<BTreeMap<String, Value>>(WRITTEN)
        .map_or_else(|_| BTreeSet::new(), |m| m.into_keys().collect())
});

const MODIFIERS: &[&str] = &[
    "Mod", "Ctrl", "Control", "Alt", "Option", "Shift", "Meta", "Cmd", "Command",
];
const NAMED: &[&str] = &[
    "Esc",
    "Escape",
    "Enter",
    "Tab",
    "Space",
    "Backspace",
    "Delete",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
];

/// Whether `k` is a key in nit's notation: steps split by a space, each modifiers and one key.
pub(super) fn is_key(k: &str) -> bool {
    !k.is_empty()
        && k.split(' ').all(|step| {
            let mut parts: Vec<&str> = step.split('+').collect();
            // "Mod++" ends in a plus key.
            if step.ends_with("++") {
                parts.truncate(parts.len() - 2);
                parts.push("+");
            }
            let Some(key) = parts.pop() else { return false };
            parts.iter().all(|m| MODIFIERS.contains(m))
                && (key.chars().count() == 1 || NAMED.contains(&key))
        })
}

/// What the schema can't say: action ids, key notation, patterns.
pub(super) fn extra(path: &[String], value: &Value) -> Result<(), String> {
    match path {
        [keys, action] if keys == "keys" => {
            // `linear.open`: a plugin's command, which only the plugin can vouch for.
            let plugin_command = action.contains('.');
            if !plugin_command && !ACTIONS.contains(action.as_str()) {
                return Err(format!("there's no action \"{action}\""));
            }
            for k in value.as_array().into_iter().flatten() {
                let k = k.as_str().unwrap_or_default();
                if !is_key(k) {
                    return Err(format!("\"{k}\" isn't a key nit knows"));
                }
            }
            Ok(())
        }
        [files, _] if files == "files" => {
            for g in value.as_array().into_iter().flatten() {
                let g = g.as_str().unwrap_or_default();
                globs(g).map_err(|e| format!("\"{g}\" isn't a pattern: {}", e.kind()))?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// `base` with `value` at `path`, when the result is a valid config.
pub(super) fn accept(base: &Value, path: &[String], value: &Value) -> Result<Value, String> {
    let node = schema_at(schema(), path).ok_or("nit has no such setting")?;
    if is_table(node) {
        return Err("this is a table of settings, not one".into());
    }
    let mut candidate = base.clone();
    set_at(&mut candidate, path, value.clone());
    if let Some(validator) = VALIDATOR.as_ref() {
        if let Some(e) = validator.iter_errors(&candidate).next() {
            return Err(e.to_string());
        }
    }
    extra(path, value)?;
    serde_json::from_value::<Config>(candidate.clone()).map_err(|e| e.to_string())?;
    Ok(candidate)
}
