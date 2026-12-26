use std::collections::BTreeSet;
use std::time::Duration;

use super::*;
use nit_app::conf::settings::{Trivy, TrivySeverity};

/// Trivy's SARIF, cut down: a vulnerability, two on one package's lines, a misconfiguration and
/// a secret, each with the severity Trivy tags its rule with.
const SARIF: &str = r#"{"runs":[{"tool":{"driver":{"rules":[
  {"id":"CVE-1","shortDescription":{"text":"braces: unbounded input\nmore"},"helpUri":"https://avd.example/cve-1","properties":{"tags":["vulnerability","security","HIGH"]}},
  {"id":"CVE-2","shortDescription":{"text":"lodash: prototype pollution"},"properties":{"tags":["vulnerability","security","MEDIUM"]}},
  {"id":"DS-0026","shortDescription":{"text":"No HEALTHCHECK defined"},"helpUri":"http://plain.example","properties":{"tags":["misconfiguration","security","LOW"]}},
  {"id":"aws-access-key-id","shortDescription":{"text":"AWS Access Key ID"},"properties":{"tags":["secret","security","CRITICAL"]}}
]}},"results":[
  {"ruleId":"CVE-2","ruleIndex":1,"locations":[{"physicalLocation":{"artifactLocation":{"uri":"package-lock.json"},"region":{"startLine":33,"endLine":37}}}]},
  {"ruleId":"CVE-1","ruleIndex":0,"locations":[{"physicalLocation":{"artifactLocation":{"uri":"package-lock.json"},"region":{"startLine":18,"endLine":22}}}]},
  {"ruleId":"CVE-1","ruleIndex":0,"locations":[{"physicalLocation":{"artifactLocation":{"uri":"package-lock.json"},"region":{"startLine":18,"endLine":22}}}]},
  {"ruleId":"DS-0026","ruleIndex":2,"locations":[{"physicalLocation":{"artifactLocation":{"uri":"Dockerfile"},"region":{"startLine":1}}}]},
  {"ruleId":"aws-access-key-id","ruleIndex":3,"locations":[{"physicalLocation":{"artifactLocation":{"uri":"config/dev.env"},"region":{"startLine":3,"endLine":3}}}]}
]}]}"#;

fn changed(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| (*p).to_owned()).collect()
}

#[test]
fn findings_come_worst_first_once_each_with_their_lines() {
    let (found, outside) = read_sarif(
        SARIF,
        &changed(&["package-lock.json", "Dockerfile", "config/dev.env"]),
        false,
        TrivyLevel::Low,
    )
    .unwrap();
    let seen: Vec<_> = found
        .iter()
        .map(|f| (f.rule.as_str(), f.severity, f.path.as_str(), f.line, f.end))
        .collect();
    assert_eq!(
        seen,
        vec![
            (
                "aws-access-key-id",
                TrivyLevel::Critical,
                "config/dev.env",
                3,
                3
            ),
            ("CVE-1", TrivyLevel::High, "package-lock.json", 18, 22),
            ("CVE-2", TrivyLevel::Medium, "package-lock.json", 33, 37),
            ("DS-0026", TrivyLevel::Low, "Dockerfile", 1, 1),
        ]
    );
    assert_eq!(outside, 0);
    // The title's first line; a link only where it's https.
    assert_eq!(found[1].title, "braces: unbounded input");
    assert_eq!(found[1].url.as_deref(), Some("https://avd.example/cve-1"));
    assert_eq!(found[3].url, None);
}

#[test]
fn findings_below_the_least_severity_are_left_out() {
    let (found, _) = read_sarif(
        SARIF,
        &changed(&["package-lock.json", "Dockerfile", "config/dev.env"]),
        false,
        TrivyLevel::High,
    )
    .unwrap();
    let rules: Vec<_> = found.iter().map(|f| f.rule.as_str()).collect();
    assert_eq!(rules, vec!["aws-access-key-id", "CVE-1"]);
}

#[test]
fn findings_in_files_the_change_leaves_alone_are_counted_unless_everything_is_asked_for() {
    let (found, outside) =
        read_sarif(SARIF, &changed(&["Dockerfile"]), false, TrivyLevel::Low).unwrap();
    assert_eq!((found.len(), outside), (1, 4));
    let (found, outside) =
        read_sarif(SARIF, &changed(&["Dockerfile"]), true, TrivyLevel::Low).unwrap();
    assert_eq!((found.len(), outside), (4, 0));
}

#[test]
fn a_result_without_a_tagged_rule_takes_its_level() {
    let sarif = r#"{"runs":[{"tool":{"driver":{"rules":[]}},"results":[
      {"ruleId":"x","level":"error","message":{"text":"bad"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"./a.ts"},"region":{"startLine":2}}}]},
      {"ruleId":"y","level":"none","message":{"text":"fine"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"a.ts"},"region":{"startLine":3}}}]}
    ]}]}"#;
    let (found, _) = read_sarif(sarif, &changed(&["a.ts"]), false, TrivyLevel::Low).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (
            found[0].severity,
            found[0].title.as_str(),
            found[0].path.as_str()
        ),
        (TrivyLevel::High, "bad", "a.ts")
    );
}

#[test]
fn an_answer_that_isnt_sarif_says_so() {
    let e = read_sarif("FATAL no db", &changed(&[]), false, TrivyLevel::Low).unwrap_err();
    assert!(e.starts_with("Trivy's answer isn't SARIF"), "{e}");
}

#[test]
fn the_settings_make_trivys_command_line() {
    let s = settings_of(&Trivy::default());
    assert!(s.on);
    assert_eq!(
        s.run.join(" "),
        "trivy fs --format sarif --quiet --scanners vuln,secret,misconfig --severity CRITICAL,HIGH,MEDIUM,LOW ."
    );
    let high = settings_of(&Trivy {
        severity: TrivySeverity::High,
        scanners: vec![TrivyScanner::Secret],
        ..Trivy::default()
    });
    assert!(high
        .run
        .join(" ")
        .contains("--scanners secret --severity CRITICAL,HIGH ."));
    assert!(
        !settings_of(&Trivy {
            scanners: vec![],
            ..Trivy::default()
        })
        .on
    );
    assert!(
        !settings_of(&Trivy {
            on: false,
            ..Trivy::default()
        })
        .on
    );
}

fn sh(script: &str) -> Vec<String> {
    vec!["sh".into(), "-c".into(), script.into()]
}

#[tokio::test]
async fn a_scan_that_prints_nothing_fails_with_its_last_words() {
    let dir = tempfile::tempdir().unwrap();
    let e = run(
        dir.path(),
        &sh("echo starting >&2; echo 'no database' >&2; exit 3"),
    )
    .await
    .unwrap_err();
    assert_eq!(e, "Trivy stopped with code 3: no database");
    assert_eq!(
        run(dir.path(), &sh("echo '{}'")).await.unwrap().trim(),
        "{}"
    );
}

#[tokio::test]
async fn a_scan_stopped_takes_its_whole_process_group_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pid");
    let script = format!(
        "echo $$ > {}; sleep 30 & sleep 30; wait",
        pid_file.display()
    );
    let root = dir.path().to_owned();
    let task = tokio::spawn(async move { run(&root, &sh(&script)).await });
    let pid = loop {
        if let Some(p) = std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|t| t.trim().parse::<i32>().ok())
        {
            break rustix::process::Pid::from_raw(p).unwrap();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    task.abort();
    let started = Instant::now();
    while rustix::process::test_kill_process_group(pid).is_ok() {
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the group is still running"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn scan_of(key: &str, state: TrivyState) -> TrivyScan {
    TrivyScan {
        seq: 0,
        state,
        key: key.into(),
        started_at: 0,
        took_ms: None,
        findings: vec![],
        outside: 0,
        error: None,
    }
}

#[tokio::test]
async fn a_co_review_waits_for_the_running_scan_of_its_patch_and_not_for_another() {
    let scans = Arc::new(Scans::default());
    scans.set(scan_of("now", TrivyState::Running));
    let later = Arc::clone(&scans);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        later.set(scan_of("other", TrivyState::Done));
        tokio::time::sleep(Duration::from_millis(30)).await;
        later.set(scan_of("now", TrivyState::Done));
    });
    let settled = scans.settled("now", Duration::from_secs(5)).await.unwrap();
    assert_eq!(
        (settled.key.as_str(), settled.state),
        ("now", TrivyState::Done)
    );
}

#[tokio::test]
async fn a_scan_still_running_when_the_wait_is_up_is_given_as_it_is() {
    let scans = Scans::default();
    scans.set(scan_of("now", TrivyState::Running));
    let settled = scans
        .settled("now", Duration::from_millis(20))
        .await
        .unwrap();
    assert_eq!(settled.state, TrivyState::Running);
    assert!(scans
        .settled("gone", Duration::from_millis(20))
        .await
        .is_none());
}

#[test]
fn trivy_has_its_database_when_its_version_names_it() {
    let full = r#"{"Version":"0.77.0","VulnerabilityDB":{"Version":2,"UpdatedAt":"2026-12-26T01:21:17Z"},"CheckBundle":{"Digest":"sha256:b5"}}"#;
    assert!(downloaded(full));
    assert!(!downloaded(r#"{"Version":"0.77.0"}"#), "an empty cache");
    assert!(
        downloaded("FATAL something else"),
        "an answer nit can't read lets Trivy say what's wrong"
    );
}

#[test]
fn only_scanning_dependencies_needs_the_database() {
    let needs = |scanners: Vec<TrivyScanner>| {
        settings_of(&Trivy {
            scanners,
            ..Trivy::default()
        })
        .needs_database
    };
    assert!(needs(vec![TrivyScanner::Vuln, TrivyScanner::Secret]));
    assert!(!needs(vec![TrivyScanner::Secret, TrivyScanner::Misconfig]));
}
