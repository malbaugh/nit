//! The text searches an agent gets.

use std::collections::HashSet;

use nit_core::{EngineError, Finder, GrepOptions, Page};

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

impl Navigator {
    /// Matches as the agent reads them: by file, definitions marked, lines cut short, a note
    /// when there's more. Nothing from a file `hidden` names; `None` when nothing matched.
    pub(super) async fn for_agent(
        &self,
        search: impl FnOnce(&Finder) -> Result<Page, EngineError> + Send + 'static,
        hidden: Hidden,
        patterns: &[String],
    ) -> Option<String> {
        let page = match self.index.ask(search).await {
            Ok(page) => page,
            Err(e) => return Some(format!("Search failed: {e}")),
        };
        let matches: Vec<_> = page.matches.iter().filter(|m| !hidden(&m.path)).collect();
        if matches.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        if let Some(e) = page.regex_error.as_deref().filter(|e| !e.is_empty()) {
            out.push(format!("Not a valid regex, searched as text: {e}"));
        }
        // Several patterns: which each line holds, and how many hits each had, none included.
        let held = |text: &str| -> Vec<&str> {
            let lower = text.to_lowercase();
            patterns
                .iter()
                .filter(|p| lower.contains(&p.to_lowercase()))
                .map(String::as_str)
                .collect()
        };
        if !patterns.is_empty() {
            let tally: Vec<String> = patterns
                .iter()
                .map(|p| {
                    let lines: Vec<&&nit_core::Match> = matches
                        .iter()
                        .filter(|m| held(&m.text).contains(&p.as_str()))
                        .collect();
                    let files: HashSet<&str> = lines.iter().map(|m| m.path.as_str()).collect();
                    let quoted = serde_json::to_string(p).unwrap_or_default();
                    match (lines.len(), files.len()) {
                        (0, _) => format!("{quoted}: none"),
                        (l, f) => format!(
                            "{quoted}: {l} line{} in {f} file{}",
                            if l == 1 { "" } else { "s" },
                            if f == 1 { "" } else { "s" }
                        ),
                    }
                })
                .collect();
            out.push(tally.join("; "));
        }
        // path:line on every hit: the next call's `at`.
        for m in matches {
            let def = if m.definition { " [def]" } else { "" };
            let tags = held(&m.text);
            let tags = if patterns.is_empty() || tags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", tags.join(", "))
            };
            out.push(format!(
                "{}:{}{tags}{def}: {}",
                m.path,
                m.line,
                cut(m.text.trim(), 200)
            ));
        }
        if page.next != 0 {
            out.push("(more matches: narrow with scope, \"src/\" or \"*.ts\")".into());
        }
        Some(out.join("\n"))
    }

    /// The agent's `grep` tool: plain text for the model, `None` when nothing matched; the caller
    /// may try the text another way first. Constraints (`*.ts`, `src/`, `!test/`, a file's path)
    /// go before the text.
    pub async fn grep_for_agent(&self, query: &str, regex: bool, hidden: Hidden) -> Option<String> {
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
    pub async fn multi_grep_for_agent(
        &self,
        patterns: &[String],
        constraints: Option<&str>,
        hidden: Hidden,
    ) -> String {
        let what = patterns.join(" | ");
        let patterns_owned = patterns.to_vec();
        let (patterns, constraints) = (patterns.to_vec(), constraints.map(str::to_owned));
        self.for_agent(
            move |f| {
                let patterns: Vec<&str> = patterns.iter().map(String::as_str).collect();
                f.multi_grep(&patterns, constraints.as_deref(), AGENT_GREP)
            },
            hidden,
            &patterns_owned,
        )
        .await
        .unwrap_or_else(|| format!("No matches for {what}."))
    }

    /// The agent's `find_files`: fuzzy file names, recently used and changed files first.
    pub async fn find_for_agent(&self, query: &str, hidden: Hidden) -> String {
        let wanted = query.to_owned();
        let found = self
            .index
            .ask(move |finder| finder.files(&wanted, 30))
            .await;
        match found.map(|files| {
            files
                .into_iter()
                .filter(|f| !hidden(&f.path))
                .collect::<Vec<_>>()
        }) {
            Ok(files) if files.is_empty() => format!(
                "No files match {}.",
                serde_json::to_string(query).unwrap_or_default()
            ),
            Ok(files) => files
                .iter()
                .map(|f| {
                    if f.git_status == "clean" {
                        f.path.clone()
                    } else {
                        format!("{} ({})", f.path, f.git_status)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Err(e) => format!("Search failed: {e}"),
        }
    }
}
