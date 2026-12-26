//! What every prompt nit writes is made of: text escaped into its tags, the budgets counted as
//! the page counts them, and the parts it is joined from.

/// Text from the change (its code, title, description, paths) as a prompt's tags carry it: it
/// can't close a tag and say something of its own.
#[must_use]
pub fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;")
}

/// [`xml`], for an attribute's quoted value.
#[must_use]
pub fn attr(s: &str) -> String {
    xml(s).replace('"', "&quot;")
}

/// What [`xml`] escaped, for text the agent copied out of a prompt.
#[must_use]
pub fn unxml(s: &str) -> String {
    s.replace("&lt;", "<").replace("&amp;", "&")
}

/// The non-empty parts, a blank line apart.
#[must_use]
pub fn join(parts: &[String]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Text with every run of whitespace as one space: how nit compares what a model quotes with
/// what's in a file.
#[must_use]
pub fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A string's length in UTF-16 units, as the page counts it: what the budgets are in.
#[must_use]
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `s.slice(0, n)` as JavaScript counts: at most `n` UTF-16 units, never splitting a character.
#[must_use]
pub fn utf16_prefix(s: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &s[..i];
        }
    }
    s
}

/// Paths as a prompt lists them, one a line.
#[must_use]
pub fn list(files: &[String]) -> String {
    files
        .iter()
        .map(|f| format!("- {}", xml(f)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The pull request's title and description as a prompt carries them, the description within
/// `most` UTF-16 units and saying so when cut; empty parts left out.
#[must_use]
pub fn title_and_description(title: Option<&str>, body: Option<&str>, most: usize) -> String {
    let title = title
        .filter(|t| !t.is_empty())
        .map_or_default(|t| format!("<pull-request-title>{}</pull-request-title>", xml(t)));
    let description = body.filter(|b| !b.trim().is_empty()).map_or_default(|b| {
        let kept = utf16_prefix(b, most);
        let note = if kept.len() < b.len() {
            " note=\"nit cut it here; the rest is on the pull request, so don't count the cut\""
        } else {
            ""
        };
        format!(
            "<pull-request-description{note}>\n{}\n</pull-request-description>",
            xml(kept)
        )
    });
    join(&[title, description])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_count_as_the_page_does_and_quotes_compare_by_words() {
        assert_eq!(utf16_prefix("a😀b", 2), "a");
        assert_eq!(utf16_len("a😀b"), 4);
        assert_eq!(squash("  a \n\t b "), "a b");
        assert_eq!(unxml(&xml("<a & b>")), "<a & b>");
    }
}
