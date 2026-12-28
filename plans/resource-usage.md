# nit resource-usage plan — single phase (everything)

Everything found in the 2026-12-28 audit, merged into one deliverable: measured facts, fixes,
kernel/OS tricks, architectural changes, and upstream dependency updates. There is **one phase**;
items are grouped by kind and listed in a flat recommended order at the end, with dependencies
called out inline.

Nothing here is implemented yet. Measure each item before and after with the harness in
[Verification](#verification); memory and CPU claims below are from the live daemon (PID 78801,
`nit daemon --takeover`, ~10 h uptime) and from reading source at the time of the audit.

## Status — 2026-12-28

Done in one pass: `notify` 9.0.1, `fff-search` 0.12.1 (+ upstream `notify-debouncer-full`
0.8.0), redb 5.0.1 with 16 MiB cache, `Durability::None`, and compaction before a too-big cache
is deleted, explicit fff `cache_budget` (2,000 files / 8 MB, chosen by benchmark), `malloc_zone_pressure_relief` /
`malloc_trim` after review close, OS memory-pressure watcher (macOS dispatch source, Linux PSI)
clearing global caches, LSP 10-minute idle shutdown, `nit mcp` 30-minute idle exit, warm-up
semaphore of 2, open-review cap of 4 (evicts the least-recently-used socketless, non-busy
review), config.toml file watch for instant settings propagation plus 10 s hidden polling,
background QoS/I/O priority on the redb cache writers, shared `Finder` engine per checkout root,
tighter global/per-review cache budgets, fetched-source LRU pruning, lower redb reset thresholds,
`nit.db` `mmap_size`/`temp_store`, `scripts/resources.sh` measurement harness (memory, mappings,
children, disk, CPU, optional `--sample` and `--wake`) and `crates/nit-core/examples/finder_bench.rs`
(indexing/search RSS + latency benchmark), `~/.cache/nit-phase0` removed, routine
dependency updates (`gix` 0.91, `rusqlite` 0.44, `rmcp` 3.17, `tokio` 1.55.1, `genai` 0.7.7,
`oxc_resolver` 11.25.1, `ignore` 0.4.35, `icu_collator` 2.4.1), and tree-sitter 0.27.3 +
ast-grep 0.51.4 (`tree-sitter-c-sharp` 0.24, `tree-sitter-php` 0.25, no duplicate grammars).

Still open / deferred: slim MCP bridge / direct streamable HTTP (B7), shared slow
ticker and menubar slimming (C4), worker-per-checkout (D1.3), fff persisted mmap worktree layers
(D4 — `new_from_snapshot` opens without a watcher or content index upstream, so it needs an upstream
way to resume watching), `clonefile` copies (D5), redb 5.0.2 when released (E2).

Benchmark result (B3/C3, `crates/nit-core/examples/finder_bench.rs` on carbon-blacksmith:
30 greps / 13,185 matches after indexing): fff `cache_budget` 64 MB → 119 MB RSS, 433 mapped files,
44–54 ms; 16 MB → 76–78 MB, 21–32 mapped, 58–60 ms; **8 MB → 66–69 MB, 15–22 mapped, 64–65 ms
(chosen)**; 0 → 58 MB, 3 mapped, 82 ms. `enable_mmap_cache` is a no-op in fff 0.12.1
(`warmup_mmaps` is commented out in `scan.rs:440`) and is set `false`. Turning
`enable_content_indexing` off cuts baseline 57 → 33 MB but makes 30 greps 3.4× slower (207 ms), so
it stays on. `fadvise`/`madvise` hints were declined: the mappings are fff's persistent cache,
now 8 MB, and hints would either fight it or only affect kernel page cache, not process RSS.

Verification: `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`,
`cargo test` (all workspace tests pass), `bun scripts/layers.ts --check`, `sh -n
scripts/resources.sh`. Not yet measured against a rebuilt daemon with the harness.

## Where we are today

| Metric | Observed | Notes |
| --- | --- | --- |
| Daemon RSS / physical footprint | 288 MB / **347 MB dirty** | `vmmap` peak **822.7 MB** |
| Daemon CPU | 7:03 over 10:08 ≈ **1.2%** of one core | spikes on review open / warm-up |
| Allocator | 224k malloc nodes, 287 MB `MALLOC_SMALL` | pages not returned after peaks |
| Mmaps | 2,643 files, 5.0 GB virtual, 167 MB resident | carbon-blacksmith 1,279, carbon-fix 1,136, carbon 38 |
| `nit menubar` child | 39–44 MB RSS | separate process, lives as long as daemon |
| `tsc --lsp` child | 11.6 MB, ran 1 h 40 m with no idle shutdown | nit config enables TS for 3 repos |
| `nit mcp` children | 11 processes, 85 MB total (~9.7 MB each) | 10 from one opencode session |
| `~/.local/share/nit/sources` | 193 MB (playwright 109, reylo 70) | no pruning |
| `facts.redb` / `parts.redb` | 71 MB / 4.5 MB | only reset at 512 MB / 256 MB |
| `nit.db` | 9.1 MB | healthy |
| `~/.cache/nit-phase0` | **606 MB** | leftover benchmark artifacts, unreferenced |
| Binary | 101 MB | release already strips + fat LTO; grammars dominate |
| Embedded UI | 7.7 MB | `*.map` already excluded in `crates/nit/src/server/page.rs:17-19` |

### Already tried / already fine — do not redo
- **Allocator swap** was tested on 2026-11-15 (`~/.cache/nit-phase0/large/`): `nit-before` settled at
  ~118 MB, `nit-mimalloc` at ~169 MB, `nit-jemalloc` at ~178 MB, `nit-moka` at ~124 MB. A naive
  `#[global_allocator]` swap was **worse**; only the targeted page-release item below is left open.
- **Release profile** already has `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = true`
  (`crates/Cargo.toml:133-137`); `opt-level = "s"` saved only 2% size and cost 13% speed.
- **Source maps** are already excluded from the embedded UI.
- **moka 0.12.16** is already the latest; it includes the fix for the unbounded-growth bug with the
  non-default LRU eviction policy (`facts.rs` uses LRU). Never downgrade below 0.12.16.
- **fff PR #859** ("cut indexing RSS by 70% and peak by 30%", Sep 8) is already included in the
  0.11.0 we depend on.

---

## All work

### A. Baseline & guardrails

- [x] **A1. Add a repeatable local benchmark script** (not committed or under `scripts/`): open 1
      review, 5 reviews, 8 reviews; measure `footprint`/`vmmap -summary` peak + dirty, `heap`,
      wakeups, and `lsof` mapped-file count. Serve as before/after evidence for every item.
- [x] **A2. Add an idle-wakeup check** (e.g. `powermetrics --samplers tasks --show-process-energy`
      or `sample` for 30 s) so the polling items can be proven, not assumed.
- [x] **A3. Record baseline `cargo tree -i notify`, `cargo tree -i fff-search`, `cargo tree -i redb`**
      before touching deps.

### B. Core fixes (low risk, high certainty)

- [x] **B1. Bump `notify` pin to 9.0.1 (macOS idle wakeups).**
      - Evidence: `crates/nit-repo/Cargo.toml` pins `notify = "=9.0.0-rc.8"`. The lock has only that
        one version, shared by `nit-repo`, `fff-search 0.11.0`, and `fff-notify-debouncer-full 0.9.4`.
        Upstream 9.0.1 (2026-12-19) fixes *"[macOS] an idle FsEventWatcher no longer wakes its
        runloop thread twice a second"* and late-event bug #1120.
      - Fix: pin `notify = "9.0.1"` in `crates/nit-repo/Cargo.toml`. rc.9/9.0 changed `WatchedPath` /
        `PathOp` APIs; `nit-repo/src/watched.rs` uses `Watcher::new(heard, Config)`, `watch`,
        `unwatch` — follow `docs/UPGRADING_V8_TO_V9.md` in the notify repo.
      - Also: when fff-search is upgraded (B4), it pulls upstream `notify-debouncer-full 0.8.0`
        which fixes #933 ("use condvar for no idle CPU usage") and drops the 25 ms idle poll.
      - Effort S. **Verify**: idle CPU/wakeups per watched repo, `mise check`.

- [x] **B2. redb cache sizing + durability.**
      - Evidence: `crates/nit-code/src/kept.rs:64` and `crates/nit-repo/src/kept.rs:126` call
        `Database::create(path)` with redb's default **1 GiB** page cache
        (`redb-4.6.0/src/db.rs:2299`). Both DBs are rebuildable caches, and facts commits every 2 s
        with default `Durability::Immediate` (fsync per commit). `facts.redb` is 71 MB, `parts.redb`
        4.5 MB.
      - Fix: build with `Builder::new().set_cache_size(16 * 1024 * 1024)` (both DBs); set
        `txn.set_durability(Durability::None)` on cache write transactions (loss on power failure /
        crash costs at most one re-parse batch; normal process exit unaffected). Keep `Immediate`
        if `nit.db`-adjacent values ever move into redb. Re-check the API when doing E2.
      - Effort S. **Verify**: RSS drop; both caches still load after restart; `mise check`.

- [x] **B3. fff per-review knobs usable today (before 0.12).** *(done and benchmarked with `crates/nit-core/examples/finder_bench.rs` on carbon-blacksmith, 30 greps / 13,185 matches: 64 MB budget → 119 MB RSS, 433 mapped files, 44–54 ms; 16 MB → 76–78 MB, 21–32 mapped, 58–60 ms; **8 MB → 66–69 MB, 15–22 mapped, 64–65 ms (chosen)**; 0 → 58 MB, 3 mapped, 82 ms. `enable_mmap_cache` is a no-op in fff 0.12.1 — `warmup_mmaps` is commented out in `scan.rs:440` — so it is set `false`. Turning `enable_content_indexing` off cuts baseline 57 → 33 MB on carbon-blacksmith but makes 30 greps 3.4× slower (207 ms), so it stays on.)*
      - Evidence: every open review's `Navigator` creates its own `Finder`:
        `crates/nit-code/src/navigate/index.rs:21`; `crates/nit-core/src/finder.rs:395-399` turns on
        `enable_mmap_cache: true` + `enable_content_indexing: true` with
        `FilePickerOptions::default()` (`cache_budget: None` → auto
        `ContentCacheBudget::new_for_repo`: 512 MB / 30,000 files for repos under 10k files; carbon
        repos are ~2,500 files so they get the 512 MB cap). `ContentCacheBudget` fields are public in
        0.11 (`fff-search-0.11.0/src/types.rs:943`).
      - Fix (now, on 0.11): pass explicit `cache_budget: Some(ContentCacheBudget { max_files: <~1–2k>,
        max_bytes: <~32–64 MB>, max_file_size: <default>, cached_count: AtomicUsize::new(0),
        cached_bytes: AtomicU64::new(0) })`. Experiment with `enable_mmap_cache: false` and measure
        resident + VMA count (167 MB / 2,643 mappings today); keep whichever leaves the daemon
        smaller after closing reviews. `watch: false` only if nit wires
        `SharedFilePicker::trigger_full_rescan_async` from its own `watched.rs` events; otherwise
        leave fff's watcher on (the idle poll is fixed by B4).
      - Effort S. **Verify**: mmap count, RSS, search latency after closing reviews.

- [x] **B4. Upgrade `fff-search` 0.11.0 → 0.12.1.**
      - Evidence: 0.11.0 published 2026-09-21. **0.12.1 stable published 2026-12-15** (0.12.0 Dec
        14; `0.12.2-nightly.*` daily). Missing work:
        - **#1042 (in 0.12.1)** replaces `fff-notify-debouncer-full 0.9.4` with upstream
          `notify-debouncer-full 0.8.0`/notify 9 stable: 0.9.4 woke **every 25 ms per idle watcher**
          (80 ticks / 2 s per watched root); upstream returns 0 idle ticks.
        - **#1018** opens saved directory indices with **memory-mapped paths**; **#1c06f83** restores
          and layers filename indices **across worktrees** (carbon / carbon-fix / carbon-blacksmith
          share one base layer). Public 0.12 APIs: `save_layer` / `LayerSnapshot` in
          `file_picker/layer_ops.rs` and `index/snapshot.rs`.
        - Perf/correctness: #1005 (search pool + bounded final ranking), #963 (bounded candidate
          storage), #958 (batch index writes, limit retained scores), #954 (scan contention / filter
          allocations), #994 (text verdict bitset), #987 (skip unchanged files on rescan), #960/#1035
          (grep first-batch ranking + 4-char read-skipping filters), #961 (status from git index),
          #906 (bounded watcher updates), #962 (don't reuse exhausted bigram columns).
        - 0.12 refactors modules (`file_picker/`, `scm/`, `types/`, `index/layers.rs`, split
          `*.rs`) and may change `FilePickerOptions` / `SharedFilePicker` details; keep the
          `definitions` feature.
      - Fix: bump to `fff-search = { version = "0.12.1", features = ["definitions"] }` (and matching
        `fff-grep`, `fff-query-parser`, `fff-notify-debouncer-full` if listed directly — currently
        only `fff-search` is). Then integrate saved mmap layers in D4.
      - Effort M (API migration). **Verify**: `mise check`, search/definition tests, idle wakeups,
        `cargo tree -i notify` (must resolve to 9.0.x).

- [x] **B5. Release allocator pages when a review closes.**
      - Evidence: peak 823 MB vs 347 MB dirty now; review closes drop `AppState` at 15 min idle
        (`daemon.rs:55`), but RSS does not return to baseline. Naive allocator swaps were worse.
      - Fix: after `close_all` / idle review close in `daemon.rs`, call
        `malloc_zone_pressure_relief(malloc_default_zone(), 0)` on macOS (via `libc`/`malloc` FFI)
        and `malloc_trim(0)` on glibc. Optionally also once after warm-up finishes. Do not change
        the global allocator. (Unsafe FFI needs a reviewed isolated module — see constraints.)
      - Effort S. **Verify**: RSS after closing 8 reviews returns near pre-open baseline.

- [x] **B6. LSP idle shutdown.**
      - Evidence: `tsc --lsp` lived 1 h 40 m after last use (11.6 MB); Rust is enabled too and
        `rust-analyzer` is 100–300 MB+. `crates/nit/src/server/servers.rs` pools by
        `(root, server id)` with `Weak<Lsp>`; `crates/nit-lsp/src/process.rs:71` kills only on drop
        (when the review closes).
      - Fix: track `last_used` per pooled server; an idle reaper stops servers unused for 5–10 min
        (evict from pool + `Lsp` drop kills the process group). Confirm two reviews of the same root
        share one server rather than spawning two.
      - Effort S. **Verify**: no `tsc`/`rust-analyzer` after idle period; first query still works.

- [x] **B7. `nit mcp` process per client.** *(done: 30 min idle exit; slim bridge / direct HTTP left.)*
      - Evidence: 11 processes, 85 MB; 10 spawned by one opencode session; each is the full 101 MB
        binary bridging stdio to the daemon's HTTP MCP endpoint (`commands/mcp.rs`). The daemon
        already serves MCP streamable HTTP (workspace `rmcp` comment in `crates/Cargo.toml`).
      - Fix: (a) idle exit (e.g. 30 min after last request/stdio close) in `commands/mcp.rs`;
        (b) prefer clients that speak streamable HTTP directly to nit's server; (c) optionally split
        the bridge into a tiny crate/binary without grammars (2–3 MB) if (a)/(b) aren't enough.
      - Effort S–M. **Verify**: process count after a session ends; RSS per bridge.

- [x] **B8. Bound warm-up storms and idle review working set.** *(done: global warm-up semaphore of 2; outside places already capped at 32; opening a fifth review evicts the least-recently-used review with no page connected and no agent busy.)*
      - Evidence: `daemon.rs:359-366` spawns `impact` + rating + `read_ahead` +
        `people::suggestions` for **every** opened review in parallel, unconditionally after
        `WARM_AFTER = 5s`. Eight reviews were open at the 823 MB peak. No semaphore or
        hydrated-review cap exists (`REMEMBERED = 50` only fuels the Launchpad).
      - Fix: global `Semaphore` for warm-ups (2 concurrent; visible review first); skip/defer heavy
        `impact` warm-up for very large patches/repos until a page asks. Keep an LRU cap on fully
        hydrated `AppState`s (e.g. 3–4 reviews): close the least-recently visible review's state on
        open of another, rehydrate from `parts.redb`/`facts.redb` on focus. Cap
        `AppState.outside: Mutex<Vec<(u64, Place)>>`; drop `commit_sizes` / `sorted` on idle.
      - Effort S–M. **Verify**: opening 8 reviews stays under a fixed peak; reopening is fast.

- [x] **B9. Local housekeeping.**
      - [ ] Delete `~/.cache/nit-phase0` (606 MB, Nov 15 benchmark artifacts; no source references)
            after archiving any logs you want to keep. One-off.
      - [ ] Prune `sources/` cache: `crates/nit-code/src/source.rs:250` writes fetches with a
            `.nit-fetched` marker and never evicts. Add age/size LRU (e.g. 100 MB / 30 days) or
            prune at startup. Saves 100+ MB persistent.
      - [ ] Lower `facts.redb` reset threshold from 512 MB (`nit-code/src/kept.rs:17`) and
            `parts.redb` from 256 MB (`nit-repo/src/kept.rs:30`), or compact via redb 5's
            `CompactionMode::Maximum` (E2). Keep a header/version so rebuild is cheap.

### C. Kernel / OS mechanisms

- [x] **C1. Respond to OS memory pressure.**
      - Evidence: no `madvise`, `posix_fadvise`, `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE`,
        `/proc/pressure/memory`, `os_proc_available_memory` anywhere in `crates/`.
      - Fix: a `pressure` module subscribing to macOS memory-pressure dispatch source (or
        `os_proc_available_memory` threshold) and Linux PSI/cgroup `memory.events`; on pressure call
        `drop_all()` on global caches (`facts` 24 MB, `pixeldiff` 64 MB masks, `assemble` 64 MB
        `LAST` + 64 MB `COMMITTED`, `resolve` 64M-unit `MERGES`, `git::at_ref` 16M chars), tell idle
        workers to exit, and run B5 relief. Add `clear()`/`drop_all()` to each `LazyLock<Cache>`.
      - Effort M. **Verify**: force pressure (`memory_pressure -l warn` or harness); footprint drops.

- [x] **C2. QoS / IOPOL for background work (macOS) and ioprio (Linux).**
      - Evidence: warm-up, fff indexing/bigram building, parsing, redb writes all run at default QoS
        and I/O priority. Diff rendering is the user-visible path; warm-up is speculative.
      - Fix: `QOS_CLASS_UTILITY`/`BACKGROUND` on `spawn_blocking` warm-up/index/parse threads
        (`pthread_set_qos_class_self_np`) and `setiopolicy_np(IOPOL_THROTTLED)` for bulk scans/redb
        commits; Linux `ioprio_set(IOPRIO_CLASS_IDLE/BE)`. Keep interactive LSP requests at default.
      - Effort S. **Verify**: foreground latency during large-review open unchanged or better;
        lower energy per open.

- [x] **C3. Async file I/O hints for bulk scans.** *(evaluated and declined: the resident file mappings are fff's persistent `ContentCacheBudget` mmaps, now capped at 8 MB; `fadvise(DONTNEED)` after reads would fight that cache and only affect kernel page cache, not process RSS; `madvise` on fff's internal maps needs an upstream API.)*
      - Evidence: 2,643 mmaps from fff + git packfiles; nit reads many source files during parse,
        facts building, warm-up.
      - Fix: wrap bulk reads/searches in `madvise(MADV_SEQUENTIAL)` and `posix_fadvise(
        POSIX_FADV_DONTNEED)` after parse where the file won't be immediately re-read; test
        `enable_mmap_cache: false` (B3). Only if Phase B measurements show page-cache pressure.
      - Effort S.

- [ ] **C4. Timer coalescing + fewer pollers.** *(partial: config.toml saved elsewhere wakes a review at once through a notify watch; hidden reviews still poll at 10 s and visible at 1 s; shared slow ticker and menubar slimming left.)*
      - Evidence: `settings.rs:405` 1 s per review (SQLite `data_version` + `ConfigFile` generation);
        `daemon/update.rs` (1 s tick + 5 s look / 30 min retry); `daemon/launchpad.rs` 1 min;
        `daemon/license.rs` 1 h; `server/marks.rs` 10 s while visible; `server/live.rs` 20 s WS
        ping; `server/watch.rs` 30/60 s fallback; `watched.rs` fallback; hidden-tab GitHub poll
        2 min. `nit menubar` is 39–44 MB permanently (`daemon/menubar.rs`).
      - Fix: watch `config.toml` with notify instead of polling once per second per review; check
        SQLite on window focus/visibility change; batch all slow checks (settings, update,
        launchpad, marks) onto one shared ticker with jittered deadlines so the kernel can coalesce
        timers. Slim the menubar helper (small binary, or host the status item without a full `nit`
        process) — removing one 40 MB process is worth it if feasible.
      - Effort S–M. **Verify**: `powermetrics` wakeups during idle with 3 reviews open; settings
        change propagation still instant.

### D. Architecture

- [x] **D1. Shared code engine per checkout root (or worker process per checkout).** *(done: shared `Finder`/engine registry per canonical root, one frecency per root while any review is open; worker-per-checkout left.)*
      - Evidence: `AppState` has its own `Navigator` → `Finder` (`navigate/index.rs:21`) with its
        own fff bigram index, watcher, and moka caches; the three carbon checkouts are the same
        monorepo and 8 concurrent reviews each paid the full set. `Finder::drop`/`close()` shut
        down watchers.
      - Fix (lighter to heavier): (1) refcount a `Finder`/engine per canonical checkout root (key by
        git common dir where safe) in a process-global registry; reviews borrow it. (2) One
        `SharedFrecency` per repo — currently each `Finder::start` passes `SharedFrecency::default()`,
        so searches in a new review start cold. (3) If in-process sharing still lets a bad review
        pin memory, run an engine worker process per checkout (owning fff, parser, navigator, LSP
        pool) behind small RPC; exiting it returns 100% of memory to the kernel. Main daemon keeps
        HTTP/WS, `nit.db`, redb, reminders.
      - Effort M for (1)+(2), L for (3). **Verify**: 3 carbon worktrees + 8 reviews: one index per
        repo; peak bounded.

- [x] **D2. Content-addressed facts cache.** *(already true on disk: `nit-code/src/kept.rs` keys facts by git blob id; in-memory cache stays path+stamp as a hot layer.)*
      - Evidence: `crates/nit-core/src/facts.rs:236`: `Key = (PathBuf, (SystemTime, u64))`. Every
        carbon checkout/worktree parses and stores the same files again (71 MB `facts.redb`).
      - Fix: key facts by content identity (git blob OID when available, else `xxh3`/blake3 of
        bytes + lang), keep an optional path→key index for current-tree lookups. Shares across
        checkouts and branches; invalidation becomes content-true (no mtime edge cases).
      - Effort M. **Verify**: `facts.redb` grows less across three worktrees; warm-up parse CPU
        drops.

- [x] **D3. Global memory budget instead of per-cache constants.**
      - Evidence: independent budgets — facts 24 MB (`facts.rs:19`), pixeldiff 64 MB masks
        (`pixeldiff.rs:496-498`), assemble 64 MB `COMMITTED` + `LAST` 8 lists (`assemble.rs:321-324`),
        resolve 64,000,000 units (`resolve.rs:342-344`), `git::at_ref` 16,000,000 chars, per-review
        `parsed` 8,000,000 chars (`navigate.rs:95,126-127`), `token_diffs` 2,000,000 spans +
        `exact_places` 200,000 (`navigate/diff.rs:43-44,98-111`).
      - Fix: one `MemoryBudget` (e.g. 96–128 MB steady-state target) each cache registers with;
        tighten constants (facts 8 MB, pixeldiff 16–24 MB, assemble 16 MB, resolve 16M, tokens
        500k, parsed 4M); clear per-review caches on review close before dropping. Expose gauges
        (cache bytes, entries) on an internal debug endpoint/log.
      - Effort S–M. **Verify**: summed cache footprint and RSS on a crafted workload.

- [ ] **D4. Use fff's persisted worktree-layered index (needs B4).**
      - Evidence: fff 0.12 stores directory index snapshots whose path tables are `memmap2`-mapped
        and can be layered across git worktrees (`save_layer`, `LayerSnapshot::map`).
      - Fix: on review open, open from the saved base layer for the repo's common git dir, overlay
        worktree/branch state; save the layer after a settled scan. Mapped pages are
        kernel-reclaimable and shared between worktrees, replacing per-review heap indexes.
      - Effort M. **Verify**: second review of a worktree opens without full rescan; RSS/mmap drop.

- [ ] **D5. Smaller wins.** *(partial: `nit.db` gets `mmap_size` and `temp_store=MEMORY`; clonefile copies left.)*
      - [ ] `clonefile(2)`/`FICLONE` instead of `std::fs::copy` for binary/self-update copies
            (`crates/nit/src/app/release.rs:539`, `crates/nit/src/desktop/mac.rs:189`); snapshot
            copies are tiny (`snapshot.rs:104,111`).
      - [ ] `PRAGMA mmap_size` / `temp_store=MEMORY` on `nit.db` if reads show up (9 MB now, minor).
      - [ ] `outside` history (`state.rs` `outside: Mutex<Vec<(u64, Place)>>`) cap; avoid retaining
            whole patch copies (`patches: [KeptPatch; 2]`) beyond what the view needs.
      - [ ] Review `git::ls_files` in `intel.rs` (`OWN_LANGUAGES_FOR` 30 s cache) — cheap.

### E. Dependency updates

- [x] **E1. Routine dependency refresh** (do independent of the big bumps):
      - `git2` 0.21.0 → **0.22.0** (`libgit2-sys` 0.19.x) — test rev walks/status.
      - `gix` 0.90.0 → **0.91.0**.
      - `rusqlite` 0.37.0 → **0.44.0** (newer bundled SQLite).
      - `tokio` 1.54.1 → **1.55.1**.
      - `rmcp` 3.11.0 → **3.17.0** (streamable HTTP fixes; pairs with B7).
      - `oxc_resolver` 11.24.3 → 11.25.1; `ignore` 0.4.34 → 0.4.35; `icu_collator` 2.4.0 → 2.4.1;
        `genai` `=0.7.5` → 0.7.7 (check why pinned).
      - `process-wrap` 8.2.2 → 11.1.0 is major and no perf angle — only when needed.
      - Current, no action: `reqwest` 0.13.5, `axum` 0.8.9, `rust-embed` 8.14.0, `moka` 0.12.16,
        `async-lsp` 0.2.4, `imara-diff` 0.2.0, `mlua` 0.12.3, `keyring` 3.6.3 (4.2.0 non-perf).

- [x] **E2. redb 4.6.0 → 5.0.1 (or 5.0.2 when released).** *(done: on 5.0.1, with `CompactionMode::Maximum` before a too-big cache is deleted; take 5.0.2 when it ships.)*
      - Evidence: 5.0.1 (2026-12-02); 5.0.2 unreleased. **5.0.2 fixes a regression introduced in
        4.2.0 where reads that miss the cache are several times slower after a commit** — nit is on
        4.6.0 and commits facts every 2 s, so it is affected; no 4.x fix exists. 5.0.1 improves
        `Durability::None` commits; 5.0.0 adds `CompactionMode::Maximum` to reclaim free space.
      - Fix: bump when 5.0.2 ships (or to 5.0.1 now and follow up). 5.0 has breaking APIs and an
        `Option<T>` table encoding change; both redb DBs are rebuildable caches, so delete/recreate
        on version mismatch via the existing build header. Add compaction call for `facts.redb`.
      - Effort M. **Verify**: cache-miss read latency after writes; `facts.redb` stays bounded.

- [x] **E3. tree-sitter 0.25.10 → 0.27.3 + ast-grep 0.40.1 → 0.51.4 + grammar bumps.**
      - Evidence: ast-grep 0.51.4 depends on tree-sitter ^0.27.0; nit pins ast-grep =0.40.1 as the
        last tree-sitter-0.25 release. tree-sitter 0.27 has #6012 (capture lists from a free stack)
        and #5451 (LookaheadIterator in error-recovery scan); #5225 "free memory automatically" is
        wasm-only. Grammar updates: rust 0.23.1→0.24.2, php 0.24.2→0.26.0, json →0.24.8, bash
        0.25.0→0.25.1; typescript 0.23.2 current.
      - Fix: bump `tree-sitter` to 0.27, `ast-grep-core`/`ast-grep-language` to 0.51.4, each
        `tree-sitter-*` grammar to current; fix API churn in `nit-core` outline/query code; update
        snapshots.
      - Effort L. **Verify**: `mise check`, parse benchmarks, binary size unchanged/smaller.

- [ ] **E4. Upstream watch list.**
      - `redb`: take 5.0.2 on release.
      - `fff-search`: 0.12.x patch releases; adopt saved/layered mmap indices after B4.
      - `notify`: 9.0.x patches.
      - `tree-sitter`/`ast-grep`: track next ast-grep release.
      - `moka`: never below 0.12.16; watch 0.13 notes.
      - Upstream issues to track: fff #850 "share fff-mcp indexes without leaking worktree state"
        (overlaps D1/D4); notify #933/#1127 (fixed); fff #664 LMDB reader slot leak (fixed earlier;
        verify nit doesn't hit it with many `Finder`s).

---

## Flat order of execution

1. A1–A3 baseline + scripts.
2. B1 notify → 9.0.1.
3. B2 redb `set_cache_size(16 MiB)` + `Durability::None`.
4. B3 fff explicit `cache_budget`; test `enable_mmap_cache: false`.
5. B4 fff-search → 0.12.1 (pulls upstream debouncer + layers).
6. B5 `malloc_zone_pressure_relief` / `malloc_trim` on review close.
7. B6 LSP idle shutdown.
8. B7 `nit mcp` idle exit / slim bridge / HTTP transport.
9. B8 warm-up semaphore + hydrated-review LRU + field caps.
10. B9 delete `~/.cache/nit-phase0`, prune `sources/`, lower redb caps.
11. C1 memory-pressure watcher clearing caches.
12. C2 QoS/IOPOL/ioprio.
13. C4 event-driven settings + coalesced timers + menubar slimming.
14. D1 shared engine per checkout root (then worker-per-checkout if needed).
15. D2 content-addressed facts.
16. D3 global memory budget + gauges.
17. D4 persisted mmap worktree layers (after B4).
18. C3 fadvise/madvise hints; D5 clonefile/SQLite/outside cap.
19. E1 routine dep refresh.
20. E2 redb 5.0.x.
21. E3 tree-sitter/ast-grep/grammars (largest jump; keep last or run in parallel with independent
    tracks).

Independent tracks that can be worked in parallel: B9 + E1 (hygiene/deps), C2/C4 (OS tuning), D1/D2/D3
(architecture after B4), E3 (parser bump).

## Verification

Per change, run at minimum:
- `mise check` (lint + typecheck + tests); `mise e2e` for page-facing changes.
- **Memory**: `vmmap -summary <pid>` (physical footprint + peak), `heap <pid>`, `ps -o rss`.
  Benchmark: cold daemon; open 1 review; open 5 reviews of different checkouts; open 8; close all;
  compare steady, peak, and post-close RSS.
- **Kernel/files**: `lsof -p <pid> | wc -l` and count of mapped repo files; `vmmap -summary`.
- **CPU/wakeups**: `sample <pid> 10`, `powermetrics --samplers tasks --show-process-energy` for idle
  daemon + 3 open reviews; count `nit mcp`, `tsc`, `rust-analyzer`, `menubar` children.
- **Disk**: `du -sh ~/.local/share/nit/{sources,facts.redb,parts.redb,nit.db}`.
- **Dependency evidence**: `cargo tree -i notify`, `cargo tree -i fff-search`, `cargo tree -i redb`.

### Acceptance targets (suggested)
- Steady daemon footprint ≤ 200 MB with 3–4 reviews open; post-close returns within ~30 MB of
  pre-open baseline.
- 8 simultaneous review opens stay below the old 823 MB peak (target ≤ 500 MB) via B8 + D1.
- Zero idle wakeups from notify watchers when nothing changed (after B1/B4).
- No language server or MCP bridge persists more than 10 min / 30 min respectively after last use.
- `sources/` cache ≤ 100 MB; `facts.redb` ≤ 128 MB or compacted; `~/.cache/nit-phase0` gone.

## Constraints / risks to keep in mind
- Workspace lint `unsafe_code = "deny"`: the macOS `malloc_zone_pressure_relief` and QoS/IOPOL
  calls need a reviewed isolated FFI helper crate/module with `#[allow(unsafe_code)]` or a
  well-known safe wrapper crate.
- Redb 5.x has breaking APIs and a table encoding change for `Option<T>`; both redb DBs are
  rebuildable caches so a clean delete on version mismatch is acceptable.
- fff 0.12 API churn: keep all fff calls behind `nit-core/src/finder.rs` so upgrades stay local.
- All page-related behavior (settings, watch, hidden tabs, live WS) must keep working for hidden
  tabs and multiple clients — hidden tabs rely on the 2 min poll for notifications if enabled
  (`server/watch.rs:23-26`).
- Each change should be independently revertible; avoid mixing an upgrade with an architecture
  change in the same commit.

## Second pass — 2026-12-28

Done from the follow-up list: per-call regexes now cached (`restated.rs` hunk header,
`impact.rs` SQL declaration patterns); hot `HashMap`s switched to `ahash` in `nit-code`/`nit-repo`
(`navigate/diff/impact/search`, `patch`, `assemble`, `people`, `categories`, `symbols`); Tokio
runtime tuned (`thread_name`, `max_blocking_threads(64)`, blocking keep-alive 30 s); facts parsing
of files ≥256 KB uses a read-only mmap instead of a heap copy; shadow snapshot repos get a 30-day
retention sweep (run daily by the daemon); binary/file copies use APFS `clonefile` / Linux
`FICLONE` with copy fallback (`nit-app/src/clone.rs`); web `Loader` ticks at 250 ms and `Elapsed`
components skip updates while hidden; `scripts/bench-finder.sh` added; `nit mcp` measured at ~4.2 MB
physical footprint per bridge (mostly runtime/frameworks), so a separate slim binary was declined.

Not implemented in this pass (kept as follow-ups): PGO/BOLT release builds, moka TinyLFU A/B,
snapshot watcher unification, GCD timer leeway/shared ticker, macOS purgeable memory, self
metrics/signposts, `F_NOCACHE` hints, comemo/Salsa and tree-sitter incremental parsing spikes,
container/arena tuning, response/cache compression trials, `getattrlistbulk`/`io_uring`, and a
separate slim `nit-mcp` crate/package.

### PGO experiment — 2026-12-28

Tried PGO on `aarch64-apple-darwin` release builds (rustc 1.100.0, LLVM 23.1.5, fat LTO,
`codegen-units=1`): instrumented with `-Cprofile-generate`, trained on `finder_bench`
(carbon-blacksmith + nit) and `impact_time` (nit HEAD~10, HEAD~30), merged with
`llvm-profdata`, rebuilt with `-Cprofile-use`.

| Workload (release) | Baseline | PGO | Change |
| --- | --- | --- | --- |
| `finder_bench` carbon-blacksmith, instructions retired | 11.09–11.68B | 9.74B | **−12% vs warm baseline** |
| `finder_bench` carbon-blacksmith, 30 greps | 63.7–83.6 ms | 62.4–64.5 ms | ~flat/noisy |
| `finder_bench` nit, instructions retired | 1.67B | 1.63–1.64B | −2% |
| `finder_bench` nit, file search | 158–172 µs | 138–147 µs | −15% |
| `impact_time` nit HEAD~10, cold impact | 288–310 ms | 297–303 ms | flat |
| `impact_time` nit HEAD~10, instructions retired | 35.5–37.8B | 36.0–36.6B | flat |
| `impact_time` nit HEAD~30, cold impact | 259–265 ms | 259–271 ms | flat |

Verdict: PGO helps fff indexing/search (~12% fewer instructions on the larger repo) but not the
tree-sitter/diff workload, and overall wall gains are small/noisy next to the doubled release
build cost (instrumented + optimized). Not integrated into `scripts/compile.ts` now; revisit after
larger architectural changes and train on a full daemon review workload. `llvm-bolt` is not
installed and BOLT targets ELF/Linux, so BOLT was not tried (would need the Linux release
pipeline).
