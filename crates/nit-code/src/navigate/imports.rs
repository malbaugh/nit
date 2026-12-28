//! Following imports to where a name is declared.

use std::collections::HashSet;
use std::sync::Arc;

use futures_util::future::{BoxFuture, FutureExt};
use nit_core::Symbol;

use nit_app::types::Side;

use super::{Navigator, Parsed, SNIPPET_LINES};

pub(super) fn last<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// A declaration found by following imports.
pub(super) struct Found {
    pub(super) path: String,
    pub(super) sym: Symbol,
    pub(super) file: Arc<Parsed>,
}

pub(super) fn line_count(text: &str) -> u32 {
    u32::try_from(text.matches('\n').count() + 1).unwrap_or(u32::MAX)
}

pub(super) fn module_top(path: String, file: Arc<Parsed>) -> Found {
    let sym = Symbol {
        name: path.rsplit('/').next().unwrap_or(&path).to_owned(),
        kind: "module",
        line: 1,
        start_col: 0,
        end_line: SNIPPET_LINES.min(line_count(&file.source)),
        end_col: 0,
        name_line: 1,
        name_col: 0,
        exported: None,
    };
    Found { path, sym, file }
}

impl Navigator {
    /// The real path an import specifier names, relative to the repo, when it is inside it.
    pub(super) fn resolve_spec(&self, from: &str, spec: &str) -> Option<String> {
        let target = self.resolver.resolve(spec, &self.root.join(from))?;
        [&self.root, &self.real_root]
            .iter()
            .find_map(|base| target.strip_prefix(base).ok()?.to_str().map(str::to_owned))
    }

    /// A name as `path` exports it on one side of the diff: declared there, renamed by
    /// `export { a as b }`, or re-exported from elsewhere. The base's exports are followed
    /// through the base.
    pub(super) fn exported_on<'a>(
        &'a self,
        path: String,
        name: String,
        side: Side,
        seen: &'a mut HashSet<String>,
    ) -> BoxFuture<'a, Option<Found>> {
        async move {
            if seen.len() > 40 || !seen.insert(format!("{path}#{name}")) {
                return None;
            }
            let file = self.parsed(&path, side).await?;
            if name == "default" {
                let d = file.shape.default_export.as_ref()?;
                if let Some(local) = &d.name {
                    return self.local(path, local.clone(), side, seen).await;
                }
                let sym = Symbol {
                    name: "default".into(),
                    kind: "default",
                    line: d.line,
                    start_col: 0,
                    end_line: (d.line + SNIPPET_LINES - 1).min(line_count(&file.source)),
                    end_col: 0,
                    name_line: d.line,
                    name_col: 0,
                    exported: None,
                };
                return Some(Found { path, sym, file });
            }
            if let Some(sym) = file.symbols.iter().find(|s| s.name == name) {
                return Some(Found {
                    path,
                    sym: sym.clone(),
                    file,
                });
            }
            if let Some(renamed) = last(&file.shape.local_exports, &name) {
                if let Some(found) = self
                    .local(path.clone(), renamed.to_owned(), side, seen)
                    .await
                {
                    return Some(found);
                }
            }
            for re in &file.shape.reexports {
                let Some(target) = self.resolve_spec(&path, &re.spec) else {
                    continue;
                };
                if re.namespace.as_deref() == Some(name.as_str()) {
                    if let Some(t) = self.parsed(&target, side).await {
                        return Some(module_top(target, t));
                    }
                    continue;
                }
                // `export *` passes every name through.
                let original = match &re.names {
                    Some(names) => last(names, &name),
                    None => Some(name.as_str()),
                };
                let Some(original) = original else { continue };
                if let Some(found) = self
                    .exported_on(target, original.to_owned(), side, seen)
                    .await
                {
                    return Some(found);
                }
            }
            None
        }
        .boxed()
    }

    /// A name inside `path`: declared there, or imported (then followed to where it's declared,
    /// on the same side: an import of the base is followed through the base).
    pub(super) fn local<'a>(
        &'a self,
        path: String,
        name: String,
        side: Side,
        seen: &'a mut HashSet<String>,
    ) -> BoxFuture<'a, Option<Found>> {
        async move {
            let file = self.parsed(&path, side).await?;
            if let Some(sym) = file.symbols.iter().find(|s| s.name == name) {
                return Some(Found {
                    path,
                    sym: sym.clone(),
                    file,
                });
            }
            let binding = file.import(&name)?;
            let target = self.resolve_spec(&path, &binding.spec)?;
            if binding.imported == "*" {
                let t = self.parsed(&target, side).await?;
                return Some(module_top(target, t));
            }
            self.exported_on(target, binding.imported.clone(), side, seen)
                .await
        }
        .boxed()
    }

    /// The package `name`, used on `line` of `path` as it is now, comes from: an import of it
    /// (`writeFileSync` from `node:fs`), or of the namespace it is read from (`fs.writeFileSync`
    /// with `import * as fs from "node:fs"`), whose specifier isn't relative and names nothing in
    /// the checkout outside `node_modules`. None for a name declared here, or brought in from the
    /// project's own files (through a tsconfig path too).
    pub async fn package_of(&self, name: &str, path: &str, line: u32) -> Option<String> {
        let file = self.parsed(path, Side::Additions).await?;
        let ns = file.namespace_of(line, name).await;
        let binding = match ns.and_then(|ns| file.import(&ns)) {
            Some(b) if b.imported == "*" => b,
            _ => file.import(name)?,
        };
        let spec = binding.spec.as_str();
        if spec.starts_with('.') || spec.starts_with('/') {
            return None;
        }
        let own = self
            .resolve_spec(path, spec)
            .is_some_and(|target| !target.split('/').any(|part| part == "node_modules"));
        (!own).then(|| spec.to_owned())
    }

    /// Follows the import of `name` used on a line (including `ns.name` for `import * as ns`).
    pub(super) async fn through_imports(
        &self,
        name: &str,
        path: &str,
        side: Side,
        line: u32,
    ) -> Option<Found> {
        let file = self.parsed(path, side).await?;
        let ns = file.namespace_of(line, name).await;
        if let Some(binding) = ns
            .and_then(|ns| file.import(&ns))
            .filter(|b| b.imported == "*")
        {
            let target = self.resolve_spec(path, &binding.spec)?;
            return self
                .exported_on(target, name.to_owned(), side, &mut HashSet::new())
                .await;
        }
        if file.import(name).is_some() {
            return self
                .local(path.to_owned(), name.to_owned(), side, &mut HashSet::new())
                .await;
        }
        None
    }
}
