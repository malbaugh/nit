//! GitHub's own security alerts for a review with a pull request, read only: Dependabot's on the
//! repository's dependencies, and code scanning's on the pull request. They show beside what the
//! scanners on this machine found, each marked as GitHub's.

use serde_json::Value;

use super::api::{Api, ApiError};
use nit_app::types::{SecurityFinding, SecurityLevel};

/// What asking for one kind of alert came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alerts {
    /// Every open alert, whichever file it is in.
    Found(Vec<SecurityFinding>),
    /// Your sign-in can't read them: GitHub's words.
    NoAccess(String),
    /// The repository has them off: GitHub's words.
    Disabled(String),
    /// GitHub didn't answer, or not in a way nit can read.
    Failed(String),
}

/// GitHub's alerts for the pull request a review is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityAlerts {
    pub dependabot: Alerts,
    pub code_scanning: Alerts,
    /// The repository's security settings, where its alerts are turned on.
    pub settings: String,
}

/// The id each kind's findings name as their scanner.
pub const DEPENDABOT: &str = "dependabot";
pub const CODE_SCANNING: &str = "code-scanning";

impl super::GitHub {
    /// GitHub's alerts for the review's pull request; `None` when there is no pull request to
    /// ask about (no sign-in, no pull request, a host that isn't GitHub).
    pub async fn alerts(&self) -> Option<SecurityAlerts> {
        let c = self.connect().await.ok()?;
        let (owner, name) = (&c.repo.owner, &c.repo.name);
        let (dependabot, code_scanning) = read(&c.api, owner, name, c.pr.number).await;
        Some(SecurityAlerts {
            dependabot,
            code_scanning,
            settings: format!(
                "https://{}/{owner}/{name}/settings/security_analysis",
                c.repo.host
            ),
        })
    }
}

/// Dependabot's open alerts on the repository, and code scanning's on pull request `number`.
pub(super) async fn read(api: &Api, owner: &str, name: &str, number: u64) -> (Alerts, Alerts) {
    let merge_ref = format!("refs/pull/{number}/merge");
    let (dependabot_at, code_scanning_at) = (
        format!("/repos/{owner}/{name}/dependabot/alerts"),
        format!("/repos/{owner}/{name}/code-scanning/alerts"),
    );
    let (dependabot_query, code_scanning_query) = (
        [("state", "open"), ("per_page", "100")],
        [
            ("state", "open"),
            ("ref", merge_ref.as_str()),
            ("per_page", "100"),
        ],
    );
    let (dependabot, code_scanning) = tokio::join!(
        api.get::<Vec<Value>>(&dependabot_at, &dependabot_query),
        api.get::<Vec<Value>>(&code_scanning_at, &code_scanning_query),
    );
    (
        answer(dependabot, dependabot_finding),
        answer(code_scanning, code_scanning_finding),
    )
}

fn answer(
    got: Result<Vec<Value>, ApiError>,
    read: fn(&Value) -> Option<SecurityFinding>,
) -> Alerts {
    match got {
        Ok(alerts) => Alerts::Found(alerts.iter().filter_map(read).collect()),
        Err(e) => refused(&e),
    }
}

/// Why GitHub gave no alerts, sorted by what puts it right: GitHub says when the repository has
/// them off; a refusal otherwise is the sign-in's.
fn refused(e: &ApiError) -> Alerts {
    let said = e.to_string();
    let lower = said.to_lowercase();
    let off = [
        "disabled",
        "not enabled",
        "no analysis found",
        "must be enabled",
    ];
    if off.iter().any(|o| lower.contains(o)) {
        return Alerts::Disabled(said);
    }
    match e {
        ApiError::Http {
            status: 401 | 403 | 404,
            ..
        } => Alerts::NoAccess(said),
        _ => Alerts::Failed(said),
    }
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// A Dependabot alert, on its manifest's first line: GitHub doesn't say which line.
fn dependabot_finding(a: &Value) -> Option<SecurityFinding> {
    let advisory = &a["security_advisory"];
    let path = text(&a["dependency"]["manifest_path"])?;
    let severity = text(&advisory["severity"])
        .or_else(|| text(&a["security_vulnerability"]["severity"]))
        .and_then(SecurityLevel::read)
        .unwrap_or(SecurityLevel::Medium);
    let rule = text(&advisory["cve_id"]).or_else(|| text(&advisory["ghsa_id"]))?;
    let package = text(&a["dependency"]["package"]["name"]);
    let summary = text(&advisory["summary"]).unwrap_or(rule);
    Some(SecurityFinding {
        scanner: DEPENDABOT.into(),
        path: path.to_owned(),
        line: 1,
        end: 1,
        severity,
        rule: rule.to_owned(),
        title: match package {
            Some(p) if !summary.contains(p) => format!("{p}: {summary}"),
            _ => summary.to_owned(),
        },
        url: text(&a["html_url"]).map(str::to_owned),
    })
}

/// A code scanning alert, where its latest instance is.
fn code_scanning_finding(a: &Value) -> Option<SecurityFinding> {
    let rule = &a["rule"];
    let at = &a["most_recent_instance"]["location"];
    let path = text(&at["path"])?;
    let line = at["start_line"]
        .as_u64()
        .and_then(|l| u32::try_from(l).ok())
        .unwrap_or(1)
        .max(1);
    let end = at["end_line"]
        .as_u64()
        .and_then(|l| u32::try_from(l).ok())
        .unwrap_or(line)
        .max(line);
    let severity = match text(&rule["security_severity_level"]).and_then(SecurityLevel::read) {
        Some(level) => level,
        None => match text(&rule["severity"]) {
            Some("error") => SecurityLevel::High,
            Some("note") => SecurityLevel::Low,
            Some("none") => return None,
            _ => SecurityLevel::Medium,
        },
    };
    let id = text(&rule["id"])?;
    let title = text(&rule["description"])
        .or_else(|| text(&rule["name"]))
        .unwrap_or(id);
    let title = match text(&a["tool"]["name"]) {
        Some(tool) => format!("{title} ({tool})"),
        None => title.to_owned(),
    };
    Some(SecurityFinding {
        scanner: CODE_SCANNING.into(),
        path: path.to_owned(),
        line,
        end,
        severity,
        rule: id.to_owned(),
        title,
        url: text(&a["html_url"]).map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::github;
    use super::*;

    fn dependabot() -> Value {
        json!([{
            "number": 3, "state": "open", "html_url": "https://github.com/o/r/security/dependabot/3",
            "dependency": { "package": { "ecosystem": "npm", "name": "lodash" }, "manifest_path": "package-lock.json" },
            "security_advisory": { "ghsa_id": "GHSA-35jh-r3h4-6jhm", "cve_id": "CVE-2021-23337", "summary": "Command Injection in lodash", "severity": "high" },
            "security_vulnerability": { "severity": "high" }
        }, {
            "number": 4, "state": "open", "html_url": "https://github.com/o/r/security/dependabot/4",
            "dependency": { "package": { "ecosystem": "npm", "name": "semver" }, "manifest_path": "web/package-lock.json" },
            "security_advisory": { "ghsa_id": "GHSA-c2qf-rxjj-qqgw", "cve_id": null, "summary": "ReDoS", "severity": "moderate" }
        }, {
            "number": 5, "state": "open", "dependency": {}, "security_advisory": { "ghsa_id": "GHSA-x" }
        }])
    }

    fn code_scanning() -> Value {
        json!([{
            "number": 9, "html_url": "https://github.com/o/r/security/code-scanning/9",
            "rule": { "id": "js/sql-injection", "severity": "error", "security_severity_level": "critical", "description": "Database query built from user-controlled sources" },
            "tool": { "name": "CodeQL" },
            "most_recent_instance": { "location": { "path": "src/db.ts", "start_line": 12, "end_line": 14 } }
        }, {
            "number": 10,
            "rule": { "id": "js/unused-local-variable", "severity": "note", "description": "Unused variable" },
            "tool": { "name": "CodeQL" },
            "most_recent_instance": { "location": { "path": "src/a.ts", "start_line": 3 } }
        }, {
            "number": 11, "rule": { "id": "x", "severity": "none" },
            "most_recent_instance": { "location": { "path": "src/a.ts", "start_line": 1 } }
        }])
    }

    #[tokio::test]
    async fn dependabots_and_code_scannings_alerts_read_as_findings_marked_as_githubs() {
        let (api, seen) = github(vec![
            ("dependabot/alerts", 200, dependabot()),
            ("code-scanning/alerts", 200, code_scanning()),
        ])
        .await;
        let (deps, code) = read(&api, "o", "r", 7).await;
        let Alerts::Found(deps) = deps else {
            panic!("{deps:?}")
        };
        let said: Vec<_> = deps
            .iter()
            .map(|f| {
                (
                    f.scanner.as_str(),
                    f.path.as_str(),
                    f.rule.as_str(),
                    f.severity,
                    f.title.as_str(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                (
                    "dependabot",
                    "package-lock.json",
                    "CVE-2021-23337",
                    SecurityLevel::High,
                    "Command Injection in lodash"
                ),
                (
                    "dependabot",
                    "web/package-lock.json",
                    "GHSA-c2qf-rxjj-qqgw",
                    SecurityLevel::Medium,
                    "semver: ReDoS"
                ),
            ],
            "the CVE where there is one; an alert without a manifest is left out"
        );
        let Alerts::Found(code) = code else {
            panic!("{code:?}")
        };
        assert_eq!(code.len(), 2, "a rule of no severity is left out");
        assert_eq!(
            (
                code[0].scanner.as_str(),
                code[0].line,
                code[0].end,
                code[0].severity
            ),
            ("code-scanning", 12, 14, SecurityLevel::Critical)
        );
        assert_eq!(
            code[0].title,
            "Database query built from user-controlled sources (CodeQL)"
        );
        assert_eq!((code[1].severity, code[1].end), (SecurityLevel::Low, 3));
        let seen = seen.lock().unwrap().join("\n");
        assert!(
            seen.contains("/repos/o/r/code-scanning/alerts?state=open&ref=refs%2Fpull%2F7%2Fmerge"),
            "{seen}"
        );
        assert!(
            seen.contains("/repos/o/r/dependabot/alerts?state=open"),
            "{seen}"
        );
    }

    #[tokio::test]
    async fn alerts_turned_off_and_a_sign_in_without_the_scope_each_say_so() {
        let (api, _) = github(vec![
            (
                "dependabot/alerts",
                403,
                json!({ "message": "Dependabot alerts are disabled for this repository." }),
            ),
            (
                "code-scanning/alerts",
                403,
                json!({ "message": "Resource not accessible by personal access token" }),
            ),
        ])
        .await;
        let (deps, code) = read(&api, "o", "r", 7).await;
        assert_eq!(
            deps,
            Alerts::Disabled("Dependabot alerts are disabled for this repository.".into())
        );
        assert_eq!(
            code,
            Alerts::NoAccess("Resource not accessible by personal access token".into())
        );

        let (api, _) = github(vec![
            (
                "dependabot/alerts",
                500,
                json!({ "message": "Server Error" }),
            ),
            (
                "code-scanning/alerts",
                404,
                json!({ "message": "no analysis found" }),
            ),
        ])
        .await;
        let (deps, code) = read(&api, "o", "r", 7).await;
        assert_eq!(deps, Alerts::Failed("Server Error".into()));
        assert_eq!(code, Alerts::Disabled("no analysis found".into()));
    }
}
