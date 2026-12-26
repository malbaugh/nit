//! The colour themes your editor has installed, read from its extensions where they are: nit shows
//! them beside its own and copies nothing.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::store::home;
use crate::sync::lock;

/// Where VS Code and the editors made from it keep their extensions, under your home folder.
const EDITORS: &[&str] = &[
    ".vscode/extensions",
    ".vscode-insiders/extensions",
    ".cursor/extensions",
    ".windsurf/extensions",
];
/// How far a theme that builds on another is followed.
const MOST_INCLUDES: u8 = 5;

/// A theme of an editor's, as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EditorTheme {
    /// Its name in config.toml: `tailwind-css-dark-enhanced`.
    pub name: String,
    /// Its name in the editor: "Tailwind CSS Dark (Enhanced)".
    pub label: String,
    pub scheme: &'static str,
    #[serde(skip)]
    file: PathBuf,
    #[serde(skip)]
    extension: PathBuf,
}

/// The themes installed now. Read again only once an extension was added or removed.
#[must_use]
pub fn installed() -> Vec<EditorTheme> {
    type Read = (Vec<Option<SystemTime>>, Vec<EditorTheme>);
    static READ: Mutex<Option<Read>> = Mutex::new(None);
    let folders: Vec<PathBuf> = EDITORS.iter().map(|e| home().join(e)).collect();
    let changed = folders
        .iter()
        .map(|f| f.metadata().and_then(|m| m.modified()).ok())
        .collect();
    let mut read = lock(&READ);
    if let Some((_, themes)) = read.as_ref().filter(|(at, _)| *at == changed) {
        return themes.clone();
    }
    let themes = themes_in(&folders);
    *read = Some((changed, themes.clone()));
    themes
}

/// The colours of an installed theme, by its name in `installed`.
#[must_use]
pub fn read(name: &str) -> Option<Value> {
    let theme = installed().into_iter().find(|t| t.name == name)?;
    let mut out = with_includes(&theme.file, &theme.extension, MOST_INCLUDES)?;
    out.insert("name".into(), theme.name.into());
    out.insert("type".into(), theme.scheme.into());
    Some(Value::Object(out))
}

/// Every theme the extensions in these folders bring, by label. Of two with one name, the newer
/// extension's (its folder ends in the version) in the first editor.
fn themes_in(folders: &[PathBuf]) -> Vec<EditorTheme> {
    let mut themes: Vec<EditorTheme> = Vec::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        let mut extensions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        extensions.sort_unstable();
        for extension in extensions.iter().rev() {
            for theme in themes_of(extension) {
                if !themes.iter().any(|t| t.name == theme.name) {
                    themes.push(theme);
                }
            }
        }
    }
    themes.sort_by_key(|t| t.label.to_lowercase());
    themes
}

fn themes_of(extension: &Path) -> Vec<EditorTheme> {
    let Some(manifest) = parsed(&extension.join("package.json")) else {
        return Vec::new();
    };
    let listed = manifest["contributes"]["themes"].as_array();
    listed
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let file = extension.join(t["path"].as_str()?);
            // The older themes in TextMate's XML aren't read.
            if file.extension()? != "json" {
                return None;
            }
            // "%name%" is a word to look up in the reader's language: the file's name says it too.
            let label = t["label"]
                .as_str()
                .filter(|l| !l.is_empty() && !l.starts_with('%'))
                .or_else(|| file.file_stem()?.to_str())?
                .to_owned();
            let name = label
                .to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            let scheme = match t["uiTheme"].as_str() {
                Some("vs" | "hc-light") => "light",
                _ => "dark",
            };
            Some(EditorTheme {
                name,
                label,
                scheme,
                file,
                extension: extension.to_owned(),
            })
        })
        .collect()
}

/// A theme's file over the one it includes: its own colours win, and its own rules come last. Only
/// files inside the extension are read.
fn with_includes(file: &Path, extension: &Path, left: u8) -> Option<Map<String, Value>> {
    let inside = file.canonicalize().ok()?;
    if !inside.starts_with(extension.canonicalize().ok()?) {
        return None;
    }
    let Value::Object(own) = parsed(&inside)? else {
        return None;
    };
    let base = own
        .get("include")
        .and_then(Value::as_str)
        .filter(|_| left > 0)
        .and_then(|i| with_includes(&inside.parent()?.join(i), extension, left - 1));
    let mut out = base.unwrap_or_default();
    for (key, value) in own {
        match (out.get_mut(&key), value) {
            (Some(Value::Object(under)), Value::Object(over)) => under.extend(over),
            (Some(Value::Array(under)), Value::Array(over)) => under.extend(over),
            (_, value) => {
                out.insert(key, value);
            }
        }
    }
    out.remove("include");
    Some(out)
}

fn parsed(file: &Path) -> Option<Value> {
    serde_json::from_str(&plain_json(&std::fs::read_to_string(file).ok()?)).ok()
}

/// JSON as editors write it, with comments and a comma after the last item, as plain JSON.
fn plain_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    // Where a comma was written that nothing has followed yet.
    let mut comma: Option<usize> = None;
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('/', Some('/')) => while chars.next_if(|c| *c != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            ('"', _) => {
                comma = None;
                out.push(c);
                while let Some(c) = chars.next() {
                    out.push(c);
                    match c {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            _ => {
                if matches!(c, '}' | ']') {
                    if let Some(at) = comma.take() {
                        out.remove(at);
                    }
                }
                if c == ',' {
                    comma = Some(out.len());
                } else if !c.is_whitespace() {
                    comma = None;
                }
                out.push(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An extensions folder with one extension, which has these files.
    fn extensions(name: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let file = dir.path().join(name).join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        dir
    }

    #[test]
    fn a_theme_is_listed_as_its_editor_names_it_and_read_over_the_one_it_includes() {
        let dir = extensions(
            "acme.dusk-1.0.0",
            &[
                (
                    "package.json",
                    r#"{"contributes": {"themes": [
                        {"label": "Dusk (Soft)", "uiTheme": "vs-dark", "path": "./themes/soft.json"},
                        {"label": "%dawn%", "uiTheme": "vs", "path": "./themes/dawn.json"},
                        {"label": "Old", "uiTheme": "vs", "path": "./old.tmTheme"}]}}"#,
                ),
                (
                    "themes/soft.json",
                    r##"{
                        // Over the base.
                        "include": "./base.json",
                        "colors": {"editor.background": "#111111",},
                        "tokenColors": [{"scope": "string", "settings": {"foreground": "#ffcc00"}}],
                    }"##,
                ),
                (
                    "themes/base.json",
                    r##"{"colors": {"editor.background": "#000000", "focusBorder": "#3366ff"},
                        "tokenColors": [{"scope": "comment", "settings": {"foreground": "#888888"}}]}"##,
                ),
            ],
        );
        let themes = themes_in(&[dir.path().to_owned(), dir.path().join("none")]);
        let listed: Vec<_> = themes
            .iter()
            .map(|t| (t.name.as_str(), t.label.as_str(), t.scheme))
            .collect();
        assert_eq!(
            listed,
            [
                ("dawn", "dawn", "light"),
                ("dusk-soft", "Dusk (Soft)", "dark")
            ]
        );
        let soft = with_includes(&themes[1].file, &themes[1].extension, 5).unwrap();
        assert_eq!(
            soft["colors"],
            json!({"editor.background": "#111111", "focusBorder": "#3366ff"})
        );
        assert_eq!(
            soft["tokenColors"][1]["scope"], "string",
            "its own rule last"
        );
    }

    #[test]
    fn a_theme_outside_its_extension_is_not_read() {
        let dir = extensions("acme.out-1.0.0", &[("package.json", "{}")]);
        let secret = dir.path().join("secret.json");
        std::fs::write(&secret, r#"{"colors": {}}"#).unwrap();
        let extension = dir.path().join("acme.out-1.0.0");
        assert_eq!(
            with_includes(&extension.join("../secret.json"), &extension, 5),
            None
        );
    }

    #[test]
    fn comments_and_last_commas_go_and_what_looks_like_them_in_a_string_stays() {
        let text = "\u{feff}{ /* a */ \"url\": \"https://a.b/*c*/, ]\", // d\n \"q\": \"\\\"//\", \"l\": [1, 2, /* e */ ], }";
        let value: Value = serde_json::from_str(&plain_json(text)).unwrap();
        assert_eq!(
            value,
            json!({"url": "https://a.b/*c*/, ]", "q": "\"//", "l": [1, 2]})
        );
    }
}
