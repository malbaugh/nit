//! nit's link to a page of a repository on its forge: the page's address after nit's scheme
//! (`nit://github.com/acme/shop/blob/main/src/total.ts#L12`) or nit's server
//! (`/github.com/acme/shop/blob/main/src/total.ts`). Its repository, its code at a branch, a file,
//! a commit, a comparison or a pull request: put `nit` in place of `https` and the page opens in
//! nit. Only reading the link is here; `daemon/links.rs` opens what it names.

/// The forges everyone uses: nit copies a repository from one with no more than a link
/// (`daemon/links.rs`), and a link to one is a repository's wherever it is written.
pub const FORGES: [&str; 4] = ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];

/// The page of a repository a link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeLink {
    /// The forge's host (`github.com`), and the repository on it (`acme`, `shop`).
    pub host: String,
    pub owner: String,
    pub name: String,
    pub page: Page,
}

/// What of the repository a link shows. A branch's name can have slashes in it, so where the
/// branch ends and the file's path begins is for the repository to say: `Tree` and `Blob` keep
/// them together, as the link has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    /// The repository: its default branch.
    Repo,
    /// `tree/<ref>/<folder>`: the code at a branch, a tag or a commit.
    Tree(String),
    /// `blob/<ref>/<path>`, and the line its `#L12` names.
    Blob { at: String, line: Option<u32> },
    /// `commit/<sha>`: what that commit changed.
    Commit(String),
    /// `compare/<base>...<head>`, or `compare/<head>` against the default branch.
    Compare(String),
    /// `pull/<n>` (GitLab's `-/merge_requests/<n>`, Gitea's `pulls/<n>`).
    Pull(u64),
    /// A page of the repository nit doesn't open (its issues, its actions): what the link called it.
    Other(String),
}

impl ForgeLink {
    /// From a `nit://` (or a build of your own's `nit-dev://`) link, or a path on nit's server.
    /// A query is left out; a fragment is read for a file's line.
    #[must_use]
    pub fn parse(link: &str) -> Option<Self> {
        let rest = ["nit://", "nit-dev://", "/"]
            .iter()
            .find_map(|start| link.strip_prefix(start))?;
        let (rest, fragment) = rest.split_once('#').unwrap_or((rest, ""));
        let rest = rest.split('?').next()?;
        let mut parts = rest.splitn(4, '/');
        let (host, owner, name) = (parts.next()?, parts.next()?, parts.next()?);
        let name = name.strip_suffix(".git").unwrap_or(name);
        // A forge's host has a dot and a name at the end, which no page of nit's (`/r/…`,
        // `/api/…`) has, and an address on your network (`192.168.1.1`) doesn't.
        let is_host = named(host)
            && host.contains('.')
            && host
                .rsplit('.')
                .next()
                .is_some_and(|end| end.bytes().any(|b| b.is_ascii_alphabetic()));
        if !(is_host && named(owner) && named(name)) {
            return None;
        }
        let tail = parts.next().unwrap_or("").trim_end_matches('/');
        // GitLab puts its pages under `-/`.
        let tail = tail.strip_prefix("-/").unwrap_or(tail);
        let (kind, what) = tail.split_once('/').unwrap_or((tail, ""));
        let what = decoded(what)?;
        let page = match kind {
            "" => Page::Repo,
            "tree" | "src" if what.is_empty() => Page::Repo,
            "tree" => Page::Tree(at(what)?),
            "blob" => Page::Blob {
                at: at(what)?,
                line: line(fragment),
            },
            "commit" => {
                let sha = what.split('/').next().unwrap_or_default();
                let is_sha =
                    (4..=64).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit());
                if !is_sha {
                    return None;
                }
                Page::Commit(sha.to_lowercase())
            }
            "compare" => Page::Compare(at(what)?),
            "pull" | "pulls" | "pull-requests" | "merge_requests" => {
                let number = what.split('/').next().unwrap_or_default();
                if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                Page::Pull(number.parse().ok()?)
            }
            other if named(other) => Page::Other(other.to_owned()),
            _ => return None,
        };
        Some(Self {
            host: host.to_lowercase(),
            owner: owner.to_owned(),
            name: name.to_owned(),
            page,
        })
    }

    /// The link to a page nit opens in `text`: a link you selected or copied, or a whole message
    /// with one in it. A link may be `https://`, `nit://` or have no scheme at all
    /// (`github.com/acme/shop/pull/7`, as a chat shows one), and Slack's `<url|label>` is read for
    /// its url. Of several, a pull request's comes first.
    ///
    /// Text holds links to every site, and most have the shape `host/owner/name`
    /// (`x.com/someone/status/1`), so only what can be a repository's page counts: a pull request,
    /// a file, a folder, a commit or a comparison on any host (your company's GitHub), and a
    /// repository itself on one of [`FORGES`] or at nit's scheme. A page nit doesn't open never does.
    #[must_use]
    pub fn find(text: &str) -> Option<Self> {
        let mut found: Vec<Self> = text
            .split(|c: char| c.is_whitespace() || "<>|\"'`()[]{}".contains(c))
            .filter_map(|word| {
                let link = as_link(word)?;
                let ours = !link.starts_with('/');
                Self::parse(&link).filter(|l| match l.page {
                    Page::Other(_) => false,
                    Page::Repo => ours || FORGES.contains(&l.host.as_str()),
                    _ => true,
                })
            })
            .collect();
        found.sort_by_key(|l| u8::from(!matches!(l.page, Page::Pull(_))));
        found.into_iter().next()
    }

    /// `owner/name`, as nit names a repository.
    #[must_use]
    pub fn repo(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    /// Where nit's server opens it: one address for each page, as GitHub spells it.
    #[must_use]
    pub fn path(&self) -> String {
        let repo = format!("/{}/{}/{}", self.host, self.owner, self.name);
        match &self.page {
            Page::Repo => repo,
            Page::Tree(at) => format!("{repo}/tree/{}", encoded(at)),
            Page::Blob { at, .. } => format!("{repo}/blob/{}", encoded(at)),
            Page::Commit(sha) => format!("{repo}/commit/{sha}"),
            Page::Compare(at) => format!("{repo}/compare/{}", encoded(at)),
            Page::Pull(number) => format!("{repo}/pull/{number}"),
            Page::Other(kind) => format!("{repo}/{kind}"),
        }
    }

    /// [`path`](Self::path) with the file's line, for a browser to open: a server never sees it.
    #[must_use]
    pub fn address(&self) -> String {
        match &self.page {
            Page::Blob { line: Some(n), .. } => format!("{}#L{n}", self.path()),
            _ => self.path(),
        }
    }
}

/// A word of text as [`ForgeLink::parse`] reads a link: `https://host/…` and `host/…` as the path
/// `/host/…` on nit's server, `nit://…` as it is. A sentence's last mark isn't the link's, and a
/// path of your disk (`/usr/local`) or another scheme's link (`ftp://`) isn't a page of a forge.
fn as_link(word: &str) -> Option<String> {
    let word = word
        .trim_start_matches(['*', '_', '~'])
        .trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '~']);
    let lower = word.to_ascii_lowercase();
    if let Some(at) = ["https://", "http://"]
        .iter()
        .find_map(|scheme| lower.starts_with(scheme).then_some(scheme.len()))
    {
        return Some(format!("/{}", &word[at..]));
    }
    if lower.starts_with("nit://") || lower.starts_with("nit-dev://") {
        return Some(word.to_owned());
    }
    (!word.starts_with('/') && !word.contains("://") && word.contains('/'))
        .then(|| format!("/{word}"))
}

/// A name in a link: the host, owner or repository, or a page's kind.
fn named(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// A ref, a ref and a path, or a comparison, as git will be given it: never an option (`-x`), a
/// step up (`..` as a folder) or a line break.
fn at(what: String) -> Option<String> {
    let is_safe = !what.is_empty()
        && !what.starts_with('-')
        && !what.split('/').any(|part| part == ".." || part == ".")
        && !what.chars().any(|c| c.is_control() || c == '\\');
    is_safe.then_some(what)
}

/// `L12`, `L12-L20` or `L12C3`: the first line.
fn line(fragment: &str) -> Option<u32> {
    let digits: String = fragment
        .strip_prefix('L')?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|n| *n > 0)
}

/// `%2F` and the rest, as text. Not text, or a `%` that isn't followed by two hex digits: not a
/// link nit reads.
fn decoded(s: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut rest = s.bytes();
    while let Some(b) = rest.next() {
        if b != b'%' {
            bytes.push(b);
            continue;
        }
        let hex = [rest.next()?, rest.next()?];
        bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
    }
    String::from_utf8(bytes).ok()
}

/// What a path has besides letters, digits, `/` and `-._~`, as `%XX`: for a link's path, and a
/// query's value.
#[must_use]
pub fn encoded(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(link: &str) -> Option<Page> {
        ForgeLink::parse(link).map(|l| l.page)
    }

    #[test]
    fn a_link_names_the_pull_request_on_its_forge_whatever_follows_its_number() {
        for link in [
            "nit://github.com/acme/shop/pull/7",
            "nit-dev://github.com/acme/shop/pull/7/files",
            "/github.com/acme/shop/pull/7",
            "/github.com/acme/shop/pull/7/commits?w=1#diff-1",
        ] {
            let pr = ForgeLink::parse(link).unwrap();
            assert_eq!(
                (pr.repo().as_str(), &pr.page),
                ("acme/shop", &Page::Pull(7)),
                "{link}"
            );
            assert_eq!(pr.path(), "/github.com/acme/shop/pull/7");
        }
        let enterprise = ForgeLink::parse("nit://git.acme.dev/team/app.v2/pull/12").unwrap();
        assert_eq!(enterprise.path(), "/git.acme.dev/team/app.v2/pull/12");
        assert_eq!(
            page("/gitlab.com/team/app/-/merge_requests/3"),
            Some(Page::Pull(3))
        );
        assert_eq!(page("/codeberg.org/team/app/pulls/4"), Some(Page::Pull(4)));
    }

    #[test]
    fn a_link_names_the_repository_its_code_a_file_a_commit_or_a_comparison() {
        assert_eq!(page("nit://github.com/acme/shop"), Some(Page::Repo));
        assert_eq!(page("/github.com/acme/shop.git/"), Some(Page::Repo));
        assert_eq!(page("/github.com/acme/shop/tree/"), Some(Page::Repo));
        assert_eq!(
            page("/github.com/acme/shop/tree/feat/rates/src"),
            Some(Page::Tree("feat/rates/src".into()))
        );
        assert_eq!(
            page("nit://github.com/acme/shop/blob/main/src/a%20b.ts#L12-L20"),
            Some(Page::Blob {
                at: "main/src/a b.ts".into(),
                line: Some(12)
            })
        );
        assert_eq!(
            page("/gitlab.com/team/app/-/blob/main/x.go"),
            Some(Page::Blob {
                at: "main/x.go".into(),
                line: None
            })
        );
        assert_eq!(
            page("/github.com/acme/shop/commit/ABC1234"),
            Some(Page::Commit("abc1234".into()))
        );
        assert_eq!(
            page("/github.com/acme/shop/compare/main...feat/rates"),
            Some(Page::Compare("main...feat/rates".into()))
        );
        assert_eq!(
            page("/github.com/acme/shop/issues/7"),
            Some(Page::Other("issues".into()))
        );
    }

    #[test]
    fn its_address_is_the_forges_own_with_the_line_for_the_browser() {
        let file =
            ForgeLink::parse("nit://github.com/acme/shop/blob/feat%2Fx/a%20b.ts#L3").unwrap();
        assert_eq!(file.path(), "/github.com/acme/shop/blob/feat/x/a%20b.ts");
        assert_eq!(
            file.address(),
            "/github.com/acme/shop/blob/feat/x/a%20b.ts#L3"
        );
        assert_eq!(ForgeLink::parse(&file.address()), Some(file));
        assert_eq!(encoded("src/ünï&.ts"), "src/%C3%BCn%C3%AF%26.ts");
    }

    #[test]
    fn a_link_is_found_in_what_you_selected_however_it_is_written() {
        let pr = |text: &str| ForgeLink::find(text).map(|l| l.path());
        let seven = Some("/github.com/acme/shop/pull/7".to_owned());
        for text in [
            "https://github.com/acme/shop/pull/7",
            "HTTPS://github.com/acme/shop/pull/7/files",
            "http://github.com/acme/shop/pull/7",
            "github.com/acme/shop/pull/7",
            "nit://github.com/acme/shop/pull/7",
            "  https://github.com/acme/shop/pull/7\n",
            // A chat's message, and Slack's own markup for a link.
            "can you look at https://github.com/acme/shop/pull/7? thanks",
            "<https://github.com/acme/shop/pull/7|acme/shop#7>",
            "(see https://github.com/acme/shop/pull/7).",
            "*https://github.com/acme/shop/pull/7*",
        ] {
            assert_eq!(pr(text), seven, "{text:?}");
        }
        // A pull request comes before the repository or an issue that came first.
        assert_eq!(
            pr("https://github.com/acme/shop/issues/3 and https://github.com/acme/shop and github.com/acme/shop/pull/7"),
            seven
        );
        assert_eq!(
            pr("https://github.com/acme/shop/issues/3 https://github.com/acme/shop/blob/main/a.ts"),
            Some("/github.com/acme/shop/blob/main/a.ts".to_owned())
        );
        assert_eq!(
            ForgeLink::find("https://github.com/acme/shop/blob/main/a.ts#L12")
                .unwrap()
                .address(),
            "/github.com/acme/shop/blob/main/a.ts#L12"
        );
        for text in [
            "",
            "PR #7",
            "acme/shop",
            "/usr/local/bin",
            "ftp://github.com/acme/shop",
            "https://youtube.com/watch?v=x",
            "https://example.com",
            // Other sites' pages have a repository's shape: a post, a profile's tab.
            "https://x.com/someone/status/2137484800105795936",
            "x.com/someone/media/",
            "https://www.linkedin.com/in/someone/details",
            // A page of a repository nit doesn't open.
            "https://github.com/acme/shop/issues/3",
        ] {
            assert_eq!(ForgeLink::find(text), None, "{text:?}");
        }
        // A pull request, a file or a commit is a repository's on any host: your company's GitHub.
        assert_eq!(
            pr("https://git.acme.dev/team/app/pull/12"),
            Some("/git.acme.dev/team/app/pull/12".to_owned())
        );
        assert_eq!(
            pr("https://github.com/acme/shop"),
            Some("/github.com/acme/shop".to_owned())
        );
        // A repository on another host only at nit's scheme, which says it is one.
        assert_eq!(pr("https://git.acme.dev/team/app"), None);
        assert_eq!(
            pr("nit://git.acme.dev/team/app"),
            Some("/git.acme.dev/team/app".to_owned())
        );
    }

    #[test]
    fn anything_else_is_not_a_link_to_a_repository() {
        for link in [
            "nit://start",
            "/r/abc/x/pull/7",
            "/assets/index.js",
            "/192.168.1.1/acme/shop",
            "/github.com/acme/shop/pull/7x",
            "/github.com/acme/shop/pull/",
            "/github.com/../shop/pull/7",
            "/github.com/acme/sh%2Fop/pull/7",
            "/github.com/acme/shop/commit/xyz",
            "/github.com/acme/shop/tree/-oops",
            "/github.com/acme/shop/blob/main/../../etc/passwd",
            "/github.com/acme/shop/blob/main/a%0Ab",
            "/github.com/acme/shop/blob/main/%zz",
            "https://github.com/acme/shop/pull/7",
        ] {
            assert_eq!(ForgeLink::parse(link), None, "{link}");
        }
    }
}
