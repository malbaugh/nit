//! Measures one repository's `Finder`: indexing time, RSS and mapped files after indexing and
//! after a batch of searches. Run it once with `enable_mmap_cache` on and once off to compare.
//!
//! `cargo run --profile local -p nit-core --example finder_bench -- <checkout>`

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use nit_core::{Finder, GrepOptions};

fn rss_kb() -> u64 {
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok();
    out.and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn mapped_files() -> usize {
    let out = Command::new("lsof")
        .args(["-p", &std::process::id().to_string()])
        .output()
        .ok();
    out.map_or(0, |o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| l.contains(" txt "))
            .count()
    })
}

fn show(label: &str, started: Instant) {
    println!(
        "{label}: elapsed={:?} rss={} MB mapped_files={}",
        started.elapsed(),
        rss_kb() / 1024,
        mapped_files()
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::args()
        .nth(1)
        .ok_or("usage: finder_bench <checkout>")?;
    if !Path::new(&root).is_dir() {
        return Err(format!("not a directory: {root}").into());
    }
    let finder = Finder::new(&root);
    let started = Instant::now();
    finder.start()?;
    let ready = finder.wait_until_ready(Duration::from_secs(120));
    show(&format!("index ready={ready}"), started);
    // Let any warm-up the index started in the background settle before counting memory.
    std::thread::sleep(Duration::from_secs(3));
    show("settled", started);

    let options = GrepOptions {
        regex: false,
        smart_case: true,
        offset: 0,
        page_size: 400,
        max_matches_per_file: 100,
        time_budget_ms: 0,
        context: 0,
        classify_definitions: false,
    };
    let queries = [
        "export",
        "function",
        "return",
        "import",
        "const",
        "interface",
        "type",
        "error",
        "create",
        "update",
    ];
    let started = Instant::now();
    let mut matches = 0usize;
    for _ in 0..3 {
        for query in queries {
            matches += finder.grep(query, options)?.matches.len();
        }
    }
    show(&format!("30 greps, {matches} matches"), started);

    let started = Instant::now();
    let files = finder.files("app", 100)?;
    show(&format!("file search, {} hits", files.len()), started);
    Ok(())
}
