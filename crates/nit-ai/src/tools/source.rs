//! A dependency's own source, at the version the checkout uses.

use std::fmt::Write;
use std::path::Path;

use super::read::read_file;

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

/// A dependency's source, found where the checkout has it installed, else fetched when that is
/// allowed: where it is, the lines of one of its files, or the lines that contain a query.
pub(super) async fn source(root: &Path, ask: &Source) -> Result<String, String> {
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
            return Ok(format!(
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
    let how = if found.fetched {
        "fetched by nit"
    } else {
        "installed"
    };
    let mut out = format!(
        "{} {} ({eco}, {how}) at {}\n",
        found.name,
        if found.version.is_empty() {
            "?"
        } else {
            &found.version
        },
        found.dir.display()
    );
    if let Some(note) = &found.note {
        let _ = writeln!(out, "{note}");
    }
    if let Some(query) = ask.find.as_deref().filter(|q| !q.is_empty()) {
        let hits = search(&found.dir, query);
        if hits.is_empty() {
            let _ = writeln!(out, "No line contains {query}.");
        } else {
            out.push_str(&hits.join("\n"));
            out.push('\n');
        }
    } else if let Some(path) = &ask.path {
        let (start, end) = ask.lines.unzip();
        out.push_str(&read_file(&found.dir, path, start, end, None).await?);
    } else {
        let _ = writeln!(out, "{}", top(&found.dir).join("  "));
        out.push_str("Search it with query, read a file with path.\n");
    }
    Ok(out)
}
