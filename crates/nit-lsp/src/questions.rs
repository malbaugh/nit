//! The questions asked of a server: definitions, references, callers and hover.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use lsp_types as lsp;
use lsp_types::request as req;

use crate::code_intel::{Answer, Place, Unanswered};

use crate::{path_of, relative, Lsp, Running, DEADLINE};

/// A hover's contents as one Markdown text: code in fences, in the order the server gave them.
pub(super) fn hover_markdown(contents: lsp::HoverContents) -> String {
    let marked = |m: lsp::MarkedString| match m {
        lsp::MarkedString::String(text) => text,
        lsp::MarkedString::LanguageString(code) => {
            format!("```{}\n{}\n```", code.language, code.value)
        }
    };
    match contents {
        lsp::HoverContents::Markup(m) => m.value,
        lsp::HoverContents::Scalar(m) => marked(m),
        lsp::HoverContents::Array(all) => {
            all.into_iter().map(marked).collect::<Vec<_>>().join("\n\n")
        }
    }
}

pub(super) fn definition_targets(
    answer: Option<lsp::GotoDefinitionResponse>,
) -> Vec<(lsp::Url, lsp::Position)> {
    match answer {
        None => Vec::new(),
        Some(lsp::GotoDefinitionResponse::Scalar(l)) => vec![(l.uri, l.range.start)],
        Some(lsp::GotoDefinitionResponse::Array(ls)) => {
            ls.into_iter().map(|l| (l.uri, l.range.start)).collect()
        }
        // A link's selection range is the name itself; its target range is the whole declaration.
        Some(lsp::GotoDefinitionResponse::Link(ls)) => ls
            .into_iter()
            .map(|l| (l.target_uri, l.target_selection_range.start))
            .collect(),
    }
}

impl Lsp {
    /// Where the identifier at `line`:`col` of `path` (new side) is defined.
    pub async fn definition(&self, path: &str, line: u32, col: u32) -> Answer<Vec<Place>> {
        let can = |c: &lsp::ServerCapabilities| c.definition_provider.is_some();
        self.goto::<req::GotoDefinition>(path, line, col, can, true)
            .await
            .into()
    }

    /// Where the type of the identifier there is defined.
    pub async fn type_definition(&self, path: &str, line: u32, col: u32) -> Answer<Vec<Place>> {
        let can = |c: &lsp::ServerCapabilities| c.type_definition_provider.is_some();
        self.goto::<req::GotoTypeDefinition>(path, line, col, can, true)
            .await
            .into()
    }

    /// What implements the interface, trait or method there.
    pub async fn implementations(&self, path: &str, line: u32, col: u32) -> Answer<Vec<Place>> {
        let can = |c: &lsp::ServerCapabilities| c.implementation_provider.is_some();
        self.goto::<req::GotoImplementation>(path, line, col, can, false)
            .await
            .into()
    }

    /// Where the function there is called from: each call.
    pub async fn incoming_calls(&self, path: &str, line: u32, col: u32) -> Answer<Vec<Place>> {
        self.callers(path, line, col).await.into()
    }

    /// Where the identifier there is used, its declaration included.
    pub async fn references(&self, path: &str, line: u32, col: u32) -> Answer<Vec<Place>> {
        self.uses(path, line, col).await.into()
    }

    /// What is known about the identifier there (its type, its docs) as Markdown, or `None` when
    /// there is nothing to say.
    pub async fn hover(&self, path: &str, line: u32, col: u32) -> Answer<Option<String>> {
        self.hovered(path, line, col).await.into()
    }

    /// The three "go to" questions, which take the same parameters and give the same answer.
    pub(super) async fn goto<R>(
        &self,
        path: &str,
        line: u32,
        col: u32,
        can: fn(&lsp::ServerCapabilities) -> bool,
        outside: bool,
    ) -> Result<Vec<Place>, Unanswered>
    where
        R: req::Request<
            Params = lsp::GotoDefinitionParams,
            Result = Option<lsp::GotoDefinitionResponse>,
        >,
    {
        let (server, at) = self.at(path, line, col, can).await?;
        let params = lsp::GotoDefinitionParams {
            text_document_position_params: at,
            work_done_progress_params: lsp::WorkDoneProgressParams::default(),
            partial_result_params: lsp::PartialResultParams::default(),
        };
        let loading = server.loading();
        let found = server.ask::<R>(params, DEADLINE).await?;
        Self::answer(
            &server,
            loading,
            self.places(&server, definition_targets(found), outside),
        )
    }

    pub(super) async fn callers(
        &self,
        path: &str,
        line: u32,
        col: u32,
    ) -> Result<Vec<Place>, Unanswered> {
        let (server, at) = self
            .at(path, line, col, |c| c.call_hierarchy_provider.is_some())
            .await?;
        let loading = server.loading();
        let prepare = lsp::CallHierarchyPrepareParams {
            text_document_position_params: at,
            work_done_progress_params: lsp::WorkDoneProgressParams::default(),
        };
        let items = server
            .ask::<req::CallHierarchyPrepare>(prepare, DEADLINE)
            .await?
            .unwrap_or_default();
        let mut found = Vec::new();
        for item in items {
            let params = lsp::CallHierarchyIncomingCallsParams {
                item,
                work_done_progress_params: lsp::WorkDoneProgressParams::default(),
                partial_result_params: lsp::PartialResultParams::default(),
            };
            let calls = server
                .ask::<req::CallHierarchyIncomingCalls>(params, DEADLINE)
                .await?;
            for call in calls.unwrap_or_default() {
                for range in call.from_ranges {
                    found.push((call.from.uri.clone(), range.start));
                }
            }
        }
        Self::answer(&server, loading, self.places(&server, found, false))
    }

    pub(super) async fn uses(
        &self,
        path: &str,
        line: u32,
        col: u32,
    ) -> Result<Vec<Place>, Unanswered> {
        let (server, at) = self
            .at(path, line, col, |c| c.references_provider.is_some())
            .await?;
        let params = lsp::ReferenceParams {
            text_document_position: at,
            context: lsp::ReferenceContext {
                include_declaration: true,
            },
            work_done_progress_params: lsp::WorkDoneProgressParams::default(),
            partial_result_params: lsp::PartialResultParams::default(),
        };
        let loading = server.loading();
        let found = server
            .ask::<req::References>(params, DEADLINE)
            .await?
            .unwrap_or_default()
            .into_iter()
            .map(|l| (l.uri, l.range.start))
            .collect();
        Self::answer(&server, loading, self.places(&server, found, false))
    }

    pub(super) async fn hovered(
        &self,
        path: &str,
        line: u32,
        col: u32,
    ) -> Result<Option<String>, Unanswered> {
        let (server, at) = self
            .at(path, line, col, |c| c.hover_provider.is_some())
            .await?;
        let params = lsp::HoverParams {
            text_document_position_params: at,
            work_done_progress_params: lsp::WorkDoneProgressParams::default(),
        };
        let loading = server.loading();
        let text = server
            .ask::<req::HoverRequest>(params, DEADLINE)
            .await?
            .map(|h| hover_markdown(h.contents))
            .filter(|t| !t.trim().is_empty());
        let none = text.is_none();
        Self::unless_loading(&server, loading, text, none)
    }
}

impl Lsp {
    /// The server and the position of `rel`:`line`:`col` in its terms, for a question it can take.
    pub(super) async fn at(
        &self,
        rel: &str,
        line: u32,
        col: u32,
        can: fn(&lsp::ServerCapabilities) -> bool,
    ) -> Result<(Arc<Running>, lsp::TextDocumentPositionParams), Unanswered> {
        if !self.serves(rel) {
            return Err(Unanswered::Unavailable(format!(
                "{} serves no {rel}",
                self.adapter.id()
            )));
        }
        let server = self.server(DEADLINE).await?;
        if !can(&server.capabilities) {
            return Err(Unanswered::Unavailable(format!(
                "the {} language server cannot answer that",
                self.adapter.id()
            )));
        }
        let Some((uri, text)) = self.sync(&server, rel) else {
            return Err(Unanswered::Unavailable(format!("{rel} could not be read")));
        };
        let row = line.saturating_sub(1);
        let source_line = text.lines().nth(row as usize).unwrap_or_default();
        let position = lsp::Position {
            line: row,
            character: server.encoding.utf16_to_here(source_line, col),
        };
        Ok((
            server,
            lsp::TextDocumentPositionParams {
                text_document: lsp::TextDocumentIdentifier { uri },
                position,
            },
        ))
    }

    /// Places in nit's terms. Outside the checkout, a place is kept only when `outside` asks
    /// (definitions: a dependency is still the answer), with its absolute path and package.
    pub(super) fn places(
        &self,
        server: &Running,
        found: Vec<(lsp::Url, lsp::Position)>,
        outside: bool,
    ) -> Vec<Place> {
        let mut lines: HashMap<PathBuf, Vec<String>> = HashMap::new();
        let (mut out, mut seen) = (Vec::new(), HashSet::new());
        for (uri, pos) in found {
            let Some(path) = path_of(&uri) else { continue };
            let (rel, there) = match relative(&self.root, &path) {
                Some(rel) => (rel, None),
                None if outside => match path.to_str() {
                    Some(abs) => (abs.to_owned(), Some(crate::outside::package_of(&path))),
                    None => continue,
                },
                None => continue,
            };
            let text = lines.entry(path.clone()).or_insert_with(|| {
                std::fs::read_to_string(&path)
                    .map_or_default(|t| t.lines().map(str::to_owned).collect())
            });
            let line = text.get(pos.line as usize).map_or("", String::as_str);
            let place = Place {
                path: rel,
                line: pos.line + 1,
                col: server.encoding.here_to_utf16(line, pos.character),
                outside: there,
            };
            if seen.insert(place.clone()) {
                out.push(place);
            }
        }
        out
    }

    /// An empty answer from a server that was loading its project when asked, or still is,
    /// means "not yet", not "none".
    pub(super) fn answer(
        server: &Running,
        asked: (bool, u64),
        found: Vec<Place>,
    ) -> Result<Vec<Place>, Unanswered> {
        let none = found.is_empty();
        Self::unless_loading(server, asked, found, none)
    }

    /// Nothing found while the server was loading (when asked, when it answered, or in between)
    /// is not an answer: the project may not be read yet.
    pub(super) fn unless_loading<T>(
        server: &Running,
        asked: (bool, u64),
        found: T,
        none: bool,
    ) -> Result<T, Unanswered> {
        let now = server.loading();
        if none && (asked.0 || now.0 || now.1 != asked.1) {
            return Err(Unanswered::NotReady);
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_come_as_locations_or_links() {
        let uri = lsp::Url::parse("file:///r/a.ts").unwrap();
        let at = |line, character| lsp::Position { line, character };
        let range = |l| lsp::Range {
            start: at(l, 2),
            end: at(l, 5),
        };
        let location = lsp::Location {
            uri: uri.clone(),
            range: range(1),
        };
        assert_eq!(
            definition_targets(Some(lsp::GotoDefinitionResponse::Scalar(location.clone()))),
            [(uri.clone(), at(1, 2))]
        );
        assert_eq!(
            definition_targets(Some(lsp::GotoDefinitionResponse::Array(vec![location]))),
            [(uri.clone(), at(1, 2))]
        );
        let link = lsp::LocationLink {
            origin_selection_range: None,
            target_uri: uri.clone(),
            target_range: lsp::Range {
                start: at(0, 0),
                end: at(9, 1),
            },
            target_selection_range: range(3),
        };
        assert_eq!(
            definition_targets(Some(lsp::GotoDefinitionResponse::Link(vec![link]))),
            [(uri, at(3, 2))],
            "the name, not the whole declaration"
        );
        assert_eq!(definition_targets(None), []);
    }
}
