//! A dependency's own source, at the version the checkout uses.

use std::fmt::Write;
use std::path::Path;

use nit_code::source::SourceLine;
use serde::Serialize;

use super::read::{read_file, FileLines};
use super::text::Said;

/// What `source` asks: the package, and text to find in it or a file of it to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Its name, with an ecosystem and a version when given: "npm:inngest@3.21.0".
    pub package: String,
    pub find: Option<String>,
    pub path: Option<String>,
    /// The file's lines to read, first and last; none reads it whole.
    pub lines: Option<(u64, u64)>,
}

/// A dependency's own source: `source`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Package {
    pub name: String,
    /// Empty when nit can't tell.
    pub version: String,
    /// "npm", "cargo", "go" or "pypi".
    pub ecosystem: String,
    /// nit fetched it from its repository; else it is the copy installed here.
    pub fetched: bool,
    /// Where it is on this machine.
    pub dir: String,
    /// Something to know first: the version is a guess, or the clone isn't at its tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub note: Option<String>,
    /// With `find`: the lines that hold it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub found: Option<Vec<SourceLine>>,
    /// With `at`: the file's lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub lines: Option<FileLines>,
    /// With neither: its folders (with `/`) and files.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub top: Option<Vec<String>>,
}

impl Package {
    /// Where it is, then what was asked of it.
    fn text(&self, query: Option<&str>) -> String {
        let mut out = format!(
            "{} {} ({}, {}) at {}\n",
            self.name,
            if self.version.is_empty() {
                "?"
            } else {
                &self.version
            },
            self.ecosystem,
            if self.fetched {
                "fetched by nit"
            } else {
                "installed"
            },
            self.dir
        );
        if let Some(note) = &self.note {
            let _ = writeln!(out, "{note}");
        }
        if let Some(found) = &self.found {
            if found.is_empty() {
                let _ = writeln!(out, "No line contains {}.", query.unwrap_or_default());
            } else {
                for hit in found {
                    let _ = writeln!(out, "{}:{}  {}", hit.path, hit.line, hit.text);
                }
            }
        } else if let Some(lines) = &self.lines {
            out.push_str(&lines.text());
        } else if let Some(top) = &self.top {
            let _ = writeln!(out, "{}", top.join("  "));
            out.push_str("Search it with query, read a file with path.\n");
        }
        out
    }
}

/// A dependency's source, found where the checkout has it installed, else fetched when that is
/// allowed: where it is, the lines of one of its files, or the lines that contain a query.
pub(super) async fn source(root: &Path, ask: &Source) -> Result<Said, String> {
    use nit_code::source::{
        fetch, guess, installed, locked, parse, repository, search, top, Caches,
    };
    let (eco, name, version) = parse(&ask.package);
    let eco = eco.unwrap_or_else(|| guess(root));
    if !nit_code::packages::valid(eco, &name) {
        return Err(format!("{name} isn't a {eco} package name."));
    }
    let caches = Caches::here(&nit_app::store::home());
    let here = installed(root, eco, &name, &caches)
        .filter(|l| version.as_ref().is_none_or(|v| *v == l.version));
    let found = if let Some(found) = here {
        found
    } else {
        if !nit_app::conf::file::ConfigFile::shared()
            .get()
            .config
            .ai
            .fetch_sources
        {
            return Err(format!(
                "{name} isn't installed for this checkout, and fetching sources is off (Settings → MCP, or ai.fetch-sources in config.toml)."
            ));
        }
        let card = nit_code::packages::lookup(eco, &name, "").await?;
        let from_registry = card["links"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l["url"].as_str())
            .find_map(repository);
        let repo = from_registry
                .or_else(|| {
                    let path: Vec<&str> = name.split('/').take(3).collect();
                    (eco == nit_code::packages::Ecosystem::Go)
                        .then(|| repository(&format!("https://{}", path.join("/"))))?
                })
                .ok_or_else(|| format!("{name} isn't installed here, and its registry names no repository nit can fetch."))?;
        let version = version
            .or_else(|| locked(root, eco, &name))
            .or_else(|| card["latest"].as_str().map(str::to_owned))
            .ok_or_else(|| format!("No version of {name} to fetch."))?;
        fetch(
            eco,
            &name,
            &version,
            &repo,
            &nit_app::store::data_dir().join("sources"),
        )
        .await?
    };
    let query = ask.find.as_deref().filter(|q| !q.is_empty());
    let mut package = Package {
        name: found.name.clone(),
        version: found.version.clone(),
        ecosystem: eco.to_string(),
        fetched: found.fetched,
        dir: found.dir.display().to_string(),
        note: found.note.clone(),
        found: None,
        lines: None,
        top: None,
    };
    if let Some(query) = query {
        package.found = Some(search(&found.dir, query));
    } else if let Some(path) = &ask.path {
        let (start, end) = ask.lines.unzip();
        package.lines = Some(read_file(&found.dir, path, start, end, None).await?);
    } else {
        package.top = Some(top(&found.dir));
    }
    Ok(Said::new(&package, package.text(query)))
}
