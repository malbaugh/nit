//! The text searches an agent gets: what each found, which nit-ai's tools answer with and write
//! out for the agent.

use std::collections::HashSet;

use nit_core::{EngineError, Finder, GrepOptions, Page};
use serde::Serialize;

use super::{cut, Navigator};

/// The files an agent's search leaves out, by repo-relative path: the guideline files a pull
/// request may have rewritten, whose rules the agent reads from the base branch instead.
pub type Hidden = fn(&str) -> bool;

/// The limits on an agent's searches.
pub(super) const AGENT_GREP: GrepOptions = GrepOptions {
    regex: false,
    smart_case: true,
    offset: 0,
    page_size: 60,
    max_matches_per_file: 8,
    time_budget_ms: 3000,
    context: 0,
    classify_definitions: true,
};

/// How long a line an agent's search shows, in characters.
const LINE_CHARS: usize = 200;

/// One line an agent's text search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub path: String,
    pub line: u32,
    /// The line, trimmed and cut at 200 characters.
    pub text: String,
    /// The line declares what it matched.
    pub definition: bool,
    /// Of several texts searched for at once, the ones this line holds.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional = nullable))]
    pub holds: Vec<String>,
}

/// How many lines, and in how many files, held one of several texts searched for at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Tally {
    pub text: String,
    pub lines: usize,
    pub files: usize,
}

/// What an agent's text search found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Hits {
    pub hits: Vec<Hit>,
    /// For several texts at once, each one's tally, those found nowhere included.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional = nullable))]
    pub tallies: Vec<Tally>,
    /// More lines matched than the search lists.
    pub more: bool,
    /// Why the regular expression didn't compile, when it didn't: the text was searched as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "testing"), ts(optional))]
    pub regex_error: Option<String>,
}

/// A file an agent's search for file names found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct FoundFile {
    pub path: String,
    /// What git says of it: "clean", "modified", "untracked"…
    pub status: String,
}

impl Navigator {
    /// What a search found, nothing from a file `hidden` names. Several `patterns`: which each
    /// line holds, and each one's tally.
    async fn for_agent(
        &self,
        search: impl FnOnce(&Finder) -> Result<Page, EngineError> + Send + 'static,
        hidden: Hidden,
        patterns: &[String],
    ) -> Result<Hits, String> {
        let page = self
            .index
            .ask(search)
            .await
            .map_err(|e| format!("Search failed: {e}"))?;
        let matches: Vec<_> = page.matches.iter().filter(|m| !hidden(&m.path)).collect();
        let held = |text: &str| -> Vec<String> {
            let lower = text.to_lowercase();
            patterns
                .iter()
                .filter(|p| lower.contains(&p.to_lowercase()))
                .cloned()
                .collect()
        };
        let hits: Vec<Hit> = matches
            .iter()
            .map(|m| Hit {
                path: m.path.clone(),
                line: m.line,
                text: cut(m.text.trim(), LINE_CHARS).to_owned(),
                definition: m.definition,
                holds: held(&m.text),
            })
            .collect();
        let tallies = patterns
            .iter()
            .map(|p| {
                let lines: Vec<&Hit> = hits.iter().filter(|h| h.holds.contains(p)).collect();
                let files: HashSet<&str> = lines.iter().map(|h| h.path.as_str()).collect();
                Tally {
                    text: p.clone(),
                    lines: lines.len(),
                    files: files.len(),
                }
            })
            .collect();
        Ok(Hits {
            more: !hits.is_empty() && page.next != 0,
            regex_error: page.regex_error.filter(|e| !e.is_empty()),
            hits,
            tallies,
        })
    }

    /// The agent's `grep`: what one text, or a regular expression, matched. Constraints
    /// (`*.ts`, `src/`, `!test/`, a file's path) go before the text.
    ///
    /// # Errors
    /// When the search itself failed, saying why.
    pub async fn grep_for_agent(
        &self,
        query: &str,
        regex: bool,
        hidden: Hidden,
    ) -> Result<Hits, String> {
        let query = query.to_owned();
        self.for_agent(
            move |f| {
                f.agent_grep(
                    &query,
                    GrepOptions {
                        regex,
                        ..AGENT_GREP
                    },
                )
            },
            hidden,
            &[],
        )
        .await
    }

    /// The agent's `multi_grep`: any of several literal patterns (name variants), in one pass.
    ///
    /// # Errors
    /// When the search itself failed, saying why.
    pub async fn multi_grep_for_agent(
        &self,
        patterns: &[String],
        constraints: Option<&str>,
        hidden: Hidden,
    ) -> Result<Hits, String> {
        let (owned, constraints) = (patterns.to_vec(), constraints.map(str::to_owned));
        self.for_agent(
            move |f| {
                let patterns: Vec<&str> = owned.iter().map(String::as_str).collect();
                f.multi_grep(&patterns, constraints.as_deref(), AGENT_GREP)
            },
            hidden,
            patterns,
        )
        .await
    }

    /// The agent's `find_files`: fuzzy file names, recently used and changed files first.
    ///
    /// # Errors
    /// When the search itself failed, saying why.
    pub async fn find_for_agent(
        &self,
        query: &str,
        hidden: Hidden,
    ) -> Result<Vec<FoundFile>, String> {
        let wanted = query.to_owned();
        let files = self
            .index
            .ask(move |finder| finder.files(&wanted, 30))
            .await
            .map_err(|e| format!("Search failed: {e}"))?;
        Ok(files
            .into_iter()
            .filter(|f| !hidden(&f.path))
            .map(|f| FoundFile {
                path: f.path,
                status: f.git_status.to_owned(),
            })
            .collect())
    }
}
