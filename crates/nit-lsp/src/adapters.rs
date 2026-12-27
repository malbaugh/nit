//! The language servers nit knows: for each, the files it serves, where its program is found on
//! this machine, how it is started, and what to say when it isn't installed.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::Value;

use crate::trust::{committed, first_file, git, on_path};

/// One language's server: how to find and start it, and the files it serves.
#[derive(Debug, Clone)]
pub struct Adapter {
    pub id: &'static str,
    /// What the page calls it.
    pub name: &'static str,
    /// How to get one, when none is installed.
    pub install: &'static str,
    /// Just the command that installs one, for nit to run or the page to copy: words, no shell.
    pub install_command: &'static str,
    /// Extension and LSP language id.
    pub languages: &'static [(&'static str, &'static str)],
    /// What the server is started with, for a checkout.
    pub initialization_options: fn(&Path) -> Value,
    /// The server for a checkout, if one is installed.
    pub find: fn(&Path) -> Option<Command>,
    /// What turning it on lets run, when the server evaluates the project's own build files
    /// (Gradle, Bundler, `MSBuild`, Cargo): shown before the reviewer turns it on.
    pub caution: Option<&'static str>,
    /// Why it isn't started for a checkout at all, if it isn't: asked before each start.
    pub declines: fn(&Path) -> Option<&'static str>,
    /// Each server nit knows for the language, in the order nit's choice (`find`) tries them.
    pub candidates: &'static [Candidate],
    /// nit's choice in plain words: what `find` picks.
    pub choice: &'static str,
    /// The one candidate you chose (`[languages.<id>] server`), when it is only that one.
    pub chosen: Option<&'static str>,
}

/// One server nit knows for a language: you can choose it over nit's choice. It is found with
/// the same guards, so choosing it never runs a program the branch committed.
#[derive(Debug, Clone, Copy)]
pub struct Candidate {
    /// What `[languages.<id>] server` names it by.
    pub id: &'static str,
    /// Its program, as you would know it.
    pub name: &'static str,
    pub find: fn(&Path) -> Option<Command>,
    /// How to get one, when none is installed.
    pub install: &'static str,
    /// The command that installs it, or "" where nit has none to run.
    pub install_command: &'static str,
}

/// A server program to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The flag that prints its version.
    pub version_arg: &'static str,
    /// Set for it and its version, over what nit runs with.
    pub env: Vec<(&'static str, String)>,
}

impl Adapter {
    /// This language's server with only `candidate` to run, its install with it; `None` when the
    /// language has no such server.
    #[must_use]
    pub fn pinned(&self, candidate: &str) -> Option<Self> {
        let c = self.candidates.iter().find(|c| c.id == candidate)?;
        Some(Self {
            find: c.find,
            install: c.install,
            install_command: c.install_command,
            chosen: Some(c.id),
            ..self.clone()
        })
    }

    pub(super) fn language_of(&self, path: &str) -> Option<&'static str> {
        let ext = Path::new(path).extension()?.to_str()?;
        self.languages
            .iter()
            .find(|(e, _)| *e == ext)
            .map(|(_, id)| *id)
    }
}

/// Every language server nit knows, one per language it serves. None runs until the reviewer
/// turns it on for the repository.
#[must_use]
pub fn adapters() -> Vec<Adapter> {
    vec![
        typescript(),
        go(),
        rust(),
        python(),
        cpp(),
        java(),
        ruby(),
        csharp(),
        php(),
        zig(),
    ]
}

/// The global `node_modules` folders: the one typescript-language-server is installed in, then
/// npm's (asked once: a version manager's shim on `PATH` can hide the real folder).
fn global_modules() -> Vec<PathBuf> {
    static NPM: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let npm = NPM.get_or_init(|| {
        let out = std::process::Command::new(on_path("npm")?)
            .args(["root", "-g"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let dir = String::from_utf8(out.stdout).ok()?;
        Some(PathBuf::from(dir.trim())).filter(|d| d.is_dir())
    });
    let beside = on_path("typescript-language-server")
        .and_then(|p| std::fs::canonicalize(p).ok())
        .and_then(|p| {
            p.ancestors()
                .find(|a| a.file_name().is_some_and(|n| n == "node_modules"))
                .map(Path::to_path_buf)
        });
    let mut out: Vec<PathBuf> = beside.into_iter().chain(npm.clone()).collect();
    out.dedup();
    out
}

/// `rel` in a global `node_modules`, if it is there.
fn beside_language_server(rel: &str) -> Option<PathBuf> {
    global_modules()
        .into_iter()
        .map(|m| m.join(rel))
        .find(|p| p.is_file())
}

/// A folder outside the checkout for a server's own files (jdtls's workspace, intelephense's
/// index), one per checkout, so nothing is written into the review.
fn scratch(server: &str, root: &Path) -> PathBuf {
    let mut h = DefaultHasher::new();
    root.hash(&mut h);
    std::env::temp_dir()
        .join("nit-lsp")
        .join(format!("{server}-{:016x}", h.finish()))
}

/// How to get jdtls, and the command nit runs for it: Homebrew's on a Mac, none elsewhere.
const JDTLS_INSTALL: (&str, &str) = if cfg!(target_os = "macos") {
    (
        "Install jdtls: brew install jdtls (it needs Java 21 or newer).",
        "brew install jdtls",
    )
} else {
    ("Install jdtls: a release from download.eclipse.org/jdtls/milestones (it needs Java 21 or newer).", "")
};

/// Java: Eclipse JDT LS (`jdtls`), its workspace kept outside the checkout. Maven and Gradle
/// imports are off, since importing a Gradle build runs it; sources are read as they are.
#[must_use]
pub(crate) fn java() -> Adapter {
    Adapter {
        id: "java",
        name: "Java",
        install: JDTLS_INSTALL.0,
        install_command: JDTLS_INSTALL.1,
        languages: &[("java", "java")],
        initialization_options: |_| {
            serde_json::json!({
                "settings": {"java": {
                    "import": {"gradle": {"enabled": false}, "maven": {"enabled": false}},
                    "autobuild": {"enabled": false},
                }},
            })
        },
        caution: None,
        declines: |_| None,
        find: jdtls,
        candidates: &[Candidate {
            id: "jdtls",
            name: "jdtls",
            find: jdtls,
            install: JDTLS_INSTALL.0,
            install_command: JDTLS_INSTALL.1,
        }],
        choice: "jdtls, from your PATH.",
        chosen: None,
    }
}

fn jdtls(root: &Path) -> Option<Command> {
    let data = scratch("jdtls", root);
    on_path("jdtls").map(|p| {
        command(
            p,
            &["-data", data.to_str().unwrap_or_default()],
            "--version",
        )
    })
}

/// Ruby: Solargraph. With a Gemfile it asks Bundler for the gems, and Bundler evaluates the
/// Gemfile, which is Ruby the branch under review can change.
#[must_use]
pub(crate) fn ruby() -> Adapter {
    Adapter {
        id: "ruby",
        name: "Ruby",
        install: "Install Solargraph: gem install solargraph",
        install_command: "gem install solargraph",
        languages: &[("rb", "ruby"), ("rake", "ruby"), ("gemspec", "ruby")],
        initialization_options: |_| serde_json::json!({"diagnostics": false, "formatting": false}),
        caution: Some("Solargraph runs Bundler, which evaluates this branch's Gemfile."),
        declines: |_| None,
        find: solargraph,
        candidates: &[Candidate {
            id: "solargraph",
            name: "Solargraph",
            find: solargraph,
            install: "Install Solargraph: gem install solargraph",
            install_command: "gem install solargraph",
        }],
        choice: "Solargraph, from your PATH.",
        chosen: None,
    }
}

fn solargraph(_: &Path) -> Option<Command> {
    on_path("solargraph").map(|p| command(p, &["stdio"], "--version"))
}

/// C#: csharp-ls, which loads the solution with `MSBuild`: a design-time build that can run the
/// project's own targets.
#[must_use]
pub(crate) fn csharp() -> Adapter {
    Adapter {
        id: "csharp",
        name: "C#",
        install: "Install csharp-ls: dotnet tool install --global csharp-ls",
        install_command: "dotnet tool install --global csharp-ls",
        languages: &[("cs", "csharp"), ("csx", "csharp")],
        initialization_options: |_| serde_json::json!({}),
        caution: Some(
            "csharp-ls loads the solution with MSBuild, which can run this branch's build targets.",
        ),
        declines: |_| None,
        find: csharp_ls,
        candidates: &[Candidate {
            id: "csharp-ls",
            name: "csharp-ls",
            find: csharp_ls,
            install: "Install csharp-ls: dotnet tool install --global csharp-ls",
            install_command: "dotnet tool install --global csharp-ls",
        }],
        choice: "csharp-ls, from your PATH or .NET's tools.",
        chosen: None,
    }
}

fn csharp_ls(_: &Path) -> Option<Command> {
    first_file(
        on_path("csharp-ls")
            .into_iter()
            .chain([home().join(".dotnet/tools/csharp-ls")]),
    )
    .map(|p| command(p, &[], "--version"))
}

/// PHP: Phpactor (open source); Intelephense (proprietary) only when it is installed and
/// Phpactor isn't, its index then kept outside the checkout. Never suggested for install.
#[must_use]
pub(crate) fn php() -> Adapter {
    Adapter {
        id: "php",
        name: "PHP",
        install: "Install Phpactor: see phpactor.readthedocs.io (composer global require phpactor/phpactor)",
        install_command: "composer global require phpactor/phpactor",
        languages: &[("php", "php"), ("phtml", "php")],
        initialization_options: |_| {
            serde_json::json!({
                "storagePath": std::env::temp_dir().join("nit-lsp").join("intelephense"),
            })
        },
        caution: None,
        declines: |_| None,
        find: |root| phpactor(root).or_else(|| intelephense(root)),
        candidates: &[
            Candidate {
                id: "phpactor",
                name: "Phpactor",
                find: phpactor,
                install: "Install Phpactor: see phpactor.readthedocs.io (composer global require phpactor/phpactor)",
                install_command: "composer global require phpactor/phpactor",
            },
            Candidate {
                id: "intelephense",
                name: "Intelephense",
                find: intelephense,
                install: "Install Intelephense from its website: nit doesn't install proprietary servers.",
                install_command: "",
            },
        ],
        choice: "Phpactor, else Intelephense when it is installed.",
        chosen: None,
    }
}

fn phpactor(_: &Path) -> Option<Command> {
    composer_program("phpactor").map(|p| command(p, &["language-server"], "--version"))
}

fn intelephense(_: &Path) -> Option<Command> {
    on_path("intelephense").map(|p| command(p, &["--stdio"], "--version"))
}

/// A server program with its arguments.
pub(super) fn command(program: PathBuf, args: &[&str], version_arg: &'static str) -> Command {
    Command {
        program,
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        version_arg,
        env: Vec::new(),
    }
}

/// Where Homebrew keeps what it installs. It leaves llvm off `PATH`, since macOS has its own.
const HOMEBREW: &[&str] = &["/opt/homebrew", "/usr/local", "/home/linuxbrew/.linuxbrew"];

/// `name` on `PATH`, or where `composer global require` puts a package's programs, which often
/// isn't on it.
fn composer_program(name: &str) -> Option<PathBuf> {
    let set = |var| std::env::var_os(var).map(PathBuf::from);
    let global = composer_homes(set("COMPOSER_HOME"), set("XDG_CONFIG_HOME"), &home())
        .into_iter()
        .map(|dir| dir.join("vendor/bin").join(name));
    first_file(on_path(name).into_iter().chain(global))
}

/// Where Composer may keep its own folder, given what its variables say.
fn composer_homes(own: Option<PathBuf>, config: Option<PathBuf>, home: &Path) -> Vec<PathBuf> {
    let config = config.unwrap_or_else(|| home.join(".config"));
    own.into_iter()
        .chain([config.join("composer"), home.join(".composer")])
        .collect()
}

pub(super) fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_default(PathBuf::from)
}

/// How to get zls, and the command nit runs for it: Homebrew's on a Mac, none elsewhere.
const ZLS_INSTALL: (&str, &str) = if cfg!(target_os = "macos") {
    (
        "Install zls: brew install zls, or a release from github.com/zigtools/zls",
        "brew install zls",
    )
} else {
    (
        "Install zls: a release from zigtools.org/zls/install, the one for your Zig.",
        "",
    )
};

/// Zig: zls, from `PATH`. It reads the project's packages by running its `build.zig`, a program
/// the branch under review writes, so turning it on says so; building on save stays off.
#[must_use]
pub fn zig() -> Adapter {
    Adapter {
        id: "zig",
        name: "Zig",
        install: ZLS_INSTALL.0,
        install_command: ZLS_INSTALL.1,
        languages: &[("zig", "zig")],
        initialization_options: |_| serde_json::json!({"enable_build_on_save": false}),
        caution: Some("zls runs this repository's build.zig to find its packages."),
        declines: |_| None,
        find: zls,
        candidates: &[Candidate {
            id: "zls",
            name: "zls",
            find: zls,
            install: ZLS_INSTALL.0,
            install_command: ZLS_INSTALL.1,
        }],
        choice: "zls, from your PATH.",
        chosen: None,
    }
}

fn zls(_: &Path) -> Option<Command> {
    on_path("zls").map(|p| command(p, &[], "--version"))
}

/// Go: gopls, from `PATH` or where `go install` puts it.
#[must_use]
pub(crate) fn go() -> Adapter {
    Adapter {
        id: "go",
        name: "Go",
        install: "Install gopls: go install golang.org/x/tools/gopls@latest",
        install_command: "go install golang.org/x/tools/gopls@latest",
        languages: &[("go", "go")],
        initialization_options: |_| serde_json::json!({}),
        caution: None,
        declines: |_| None,
        find: gopls,
        candidates: &[Candidate {
            id: "gopls",
            name: "gopls",
            find: gopls,
            install: "Install gopls: go install golang.org/x/tools/gopls@latest",
            install_command: "go install golang.org/x/tools/gopls@latest",
        }],
        choice: "gopls, from your PATH or where go install puts it.",
        chosen: None,
    }
}

fn gopls(_: &Path) -> Option<Command> {
    let gopath = std::env::var_os("GOPATH").map_or_else(|| home().join("go"), PathBuf::from);
    first_file(
        on_path("gopls")
            .into_iter()
            .chain([gopath.join("bin/gopls")]),
    )
    .map(|p| command(p, &[], "version"))
}

/// Rust: rust-analyzer, with build scripts, proc macros and checks off. It still asks Cargo for
/// the project's shape, and Cargo would follow the checkout's `rust-toolchain.toml` (a toolchain
/// at a `path`) and `.cargo/config.toml` (`build.rustc`, `rustc-wrapper`): programs the branch
/// under review can name. So it runs with your own toolchain and its `rustc`, named in the
/// environment (which beats both files), and no wrapper. A `rust-analyzer.toml` in the checkout
/// beats anything nit sends, so with one it isn't started. rustup's proxy counts only when a
/// toolchain has the component.
#[must_use]
pub fn rust() -> Adapter {
    Adapter {
        id: "rust",
        name: "Rust",
        install: "Install rust-analyzer: rustup component add rust-analyzer",
        install_command: "rustup component add rust-analyzer",
        languages: &[("rs", "rust")],
        initialization_options: |_| {
            serde_json::json!({
                "cargo": {"buildScripts": {"enable": false}},
                "procMacro": {"enable": false},
                "checkOnSave": false,
            })
        },
        caution: Some(
            "rust-analyzer runs Cargo, which reads this branch's Cargo.toml and .cargo/config.toml and can fetch the dependencies they name. It runs your default toolchain and its rustc, not one or a wrapper the branch names, and it isn't started on a branch with a rust-analyzer.toml.",
        ),
        // A workspace's rust-analyzer.toml beats what nit sends (rust-analyzer's config getters
        // read it before the client's), can't be turned off, and can name commands
        // (`check.overrideCommand`, `procMacro.server`, `cargo.extraEnv`, ...).
        declines: |root| {
            rust_analyzer_toml(root).then_some(
                "This branch has a rust-analyzer.toml, which can name programs for rust-analyzer to run, so nit doesn't start it here.",
            )
        },
        find: rust_analyzer_on_path,
        candidates: &[Candidate {
            id: "rust-analyzer",
            name: "rust-analyzer",
            find: rust_analyzer_on_path,
            install: "Install rust-analyzer: rustup component add rust-analyzer",
            install_command: "rustup component add rust-analyzer",
        }],
        choice: "rust-analyzer, run with your own toolchain.",
        chosen: None,
    }
}

fn rust_analyzer_on_path(_: &Path) -> Option<Command> {
    let rustup =
        std::env::var_os("RUSTUP_HOME").map_or_else(|| home().join(".rustup"), PathBuf::from);
    on_path("rust-analyzer").and_then(|found| rust_analyzer(found, &rustup, default_toolchain()))
}

/// Whether git tracks, or the worktree holds, a `rust-analyzer.toml` (or `.rust-analyzer.toml`)
/// anywhere in the checkout, ignored folders too, in any letter case. When git can't say, it
/// does.
fn rust_analyzer_toml(root: &Path) -> bool {
    let listed = git(root)
        .args(["ls-files", "-z", "--cached", "--others", "--"])
        .args([
            ":(icase,glob)**/rust-analyzer.toml",
            ":(icase,glob)**/.rust-analyzer.toml",
        ])
        .output();
    match listed {
        Ok(out) if out.status.success() => !out.stdout.is_empty(),
        _ => true,
    }
}

/// rustup's default toolchain, asked outside any checkout (from home) so no
/// `rust-toolchain.toml` counts; asked once.
fn default_toolchain() -> Option<&'static str> {
    static DEFAULT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    DEFAULT
        .get_or_init(|| {
            let rustup = first_file(
                on_path("rustup")
                    .into_iter()
                    .chain([home().join(".cargo/bin/rustup")]),
            )?;
            let out = std::process::Command::new(rustup)
                .arg("default")
                .current_dir(home())
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()?;
            // "stable-aarch64-apple-darwin (default)"
            let text = String::from_utf8(out.stdout).ok()?;
            text.split_whitespace().next().map(str::to_owned)
        })
        .as_deref()
}

/// rust-analyzer at `found`, run with a toolchain under `rustup` (the default, else the first
/// that has the program needed) and that toolchain's `rustc`, with no rustc wrapper:
/// the environment beats the checkout's `rust-toolchain.toml` and `.cargo/config.toml`. rustup's
/// proxy with no toolchain that has rust-analyzer is none.
fn rust_analyzer(found: PathBuf, rustup: &Path, default: Option<&str>) -> Option<Command> {
    let proxy = std::fs::canonicalize(&found)
        .ok()
        .and_then(|p| p.file_name().map(|n| n == "rustup"))
        .unwrap_or(false);
    let toolchains = rustup.join("toolchains");
    let has = |t: &str, tool: &str| toolchains.join(t).join("bin").join(tool).is_file();
    let mut names: Vec<String> = std::fs::read_dir(&toolchains).map_or_default(|d| {
        d.flatten()
            .filter_map(|t| t.file_name().into_string().ok())
            .collect()
    });
    names.sort_unstable();
    // The default when it has `tool`, else the first that does.
    let with = |tool: &str| {
        default
            .filter(|t| has(t, tool))
            .map(str::to_owned)
            .or_else(|| names.iter().find(|t| has(t, tool)).cloned())
    };
    // rustup's proxy runs the toolchain's rust-analyzer; one of its own still runs Cargo
    // through rustup's proxy, when there is one.
    let toolchain = if proxy {
        Some(with("rust-analyzer")?)
    } else {
        with("rustc")
    };
    let rustc = match &toolchain {
        Some(t) => toolchains.join(t).join("bin/rustc"),
        // No toolchain of rustup's: the rustc on PATH, unless it is rustup's proxy.
        None => on_path("rustc")
            .and_then(|p| std::fs::canonicalize(p).ok())
            .filter(|p| p.file_name().is_some_and(|n| n != "rustup"))
            .unwrap_or_else(|| "rustc".into()),
    };
    let rustc = rustc.to_string_lossy().into_owned();
    let mut env = vec![
        ("RUSTC", rustc.clone()),
        ("CARGO_BUILD_RUSTC", rustc),
        ("RUSTC_WRAPPER", String::new()),
        ("RUSTC_WORKSPACE_WRAPPER", String::new()),
        ("CARGO_BUILD_RUSTC_WRAPPER", String::new()),
        ("CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER", String::new()),
    ];
    env.extend(toolchain.map(|t| ("RUSTUP_TOOLCHAIN", t)));
    Some(Command {
        env,
        ..command(found, &[], "--version")
    })
}

/// Python: basedpyright, else pyright: the project's virtual environment or `node_modules` first
/// (one git doesn't track: a server the branch under review committed is never run), then
/// `PATH`.
#[must_use]
pub(crate) fn python() -> Adapter {
    Adapter {
        id: "python",
        name: "Python",
        install: "Install basedpyright: pip install basedpyright (or pyright: npm i -g pyright)",
        install_command: "pip install basedpyright",
        languages: &[("py", "python"), ("pyi", "python")],
        initialization_options: |_| serde_json::json!({}),
        caution: None,
        declines: |_| None,
        find: |root| pyright(root, &["basedpyright-langserver", "pyright-langserver"]),
        candidates: &[
            Candidate {
                id: "basedpyright",
                name: "basedpyright",
                find: |root| pyright(root, &["basedpyright-langserver"]),
                install: "Install basedpyright: pip install basedpyright",
                install_command: "pip install basedpyright",
            },
            Candidate {
                id: "pyright",
                name: "pyright",
                find: |root| pyright(root, &["pyright-langserver"]),
                install: "Install pyright: npm i -g pyright",
                install_command: "npm i -g pyright",
            },
        ],
        choice: "basedpyright, else pyright: the project's own first, then the one on your PATH.",
        chosen: None,
    }
}

/// The first of `names`: the project's virtual environment or `node_modules` first (one git
/// doesn't track), then `PATH`.
fn pyright(root: &Path, names: &[&str]) -> Option<Command> {
    let local = names.iter().flat_map(|n| {
        [
            root.join(".venv/bin").join(n),
            root.join("venv/bin").join(n),
            root.join("node_modules/.bin").join(n),
        ]
    });
    // The project's own only when it was installed there, not committed.
    let local = local.filter(|p| p.is_file()).find(|p| !committed(root, p));
    local
        .or_else(|| names.iter().find_map(|n| on_path(n)))
        .map(|p| command(p, &["--stdio"], "--version"))
}

/// How to get clangd, and the command nit runs for it: Homebrew's on a Mac; elsewhere your
/// system's package, which needs your password, so nit runs none.
const CLANGD_INSTALL: (&str, &str) = if cfg!(target_os = "macos") {
    ("Install clangd: brew install llvm, or the Xcode command line tools. It answers best with a compile_commands.json.", "brew install llvm")
} else {
    ("Install clangd: your system's clangd package (sudo apt install clangd), or a release from github.com/clangd/clangd. It answers best with a compile_commands.json.", "")
};

/// C and C++: clangd, without its background index (which writes into the checkout).
#[must_use]
pub(crate) fn cpp() -> Adapter {
    Adapter {
        id: "cpp",
        name: "C++",
        install: CLANGD_INSTALL.0,
        install_command: CLANGD_INSTALL.1,
        languages: &[
            ("c", "c"),
            ("h", "cpp"),
            ("cc", "cpp"),
            ("cpp", "cpp"),
            ("cxx", "cpp"),
            ("hh", "cpp"),
            ("hpp", "cpp"),
        ],
        initialization_options: |_| serde_json::json!({}),
        caution: None,
        declines: |_| None,
        find: clangd,
        candidates: &[Candidate {
            id: "clangd",
            name: "clangd",
            find: clangd,
            install: CLANGD_INSTALL.0,
            install_command: CLANGD_INSTALL.1,
        }],
        choice: "clangd, from your PATH or Homebrew's llvm.",
        chosen: None,
    }
}

fn clangd(_: &Path) -> Option<Command> {
    let homebrew = HOMEBREW
        .iter()
        .map(|dir| Path::new(dir).join("opt/llvm/bin/clangd"));
    first_file(on_path("clangd").into_iter().chain(homebrew))
        .map(|p| command(p, &["--background-index=false"], "--version"))
}

/// TypeScript and JavaScript: the project's own TypeScript 7 (`tsc --lsp`), else
/// `typescript-language-server` on `PATH` (which needs TypeScript 5 or 6 in the project), else
/// tsrs, TypeScript 7's compiler in Rust, the project's or on `PATH`. Nothing is downloaded.
#[must_use]
pub fn typescript() -> Adapter {
    Adapter {
        id: "typescript",
        name: "TypeScript",
        install: "Add TypeScript 7 to the project (its tsc runs as the server), or install typescript-language-server or tsrs.",
        install_command: "npm i -g typescript-language-server typescript",
        languages: &[
            ("ts", "typescript"),
            ("mts", "typescript"),
            ("cts", "typescript"),
            ("tsx", "typescriptreact"),
            ("js", "javascript"),
            ("mjs", "javascript"),
            ("cjs", "javascript"),
            ("jsx", "javascriptreact"),
        ],
        // typescript-language-server finds TypeScript only in the project; without one there,
        // it gets the TypeScript installed beside it (`npm i -g typescript-language-server
        // typescript`). TypeScript 7's own server ignores this.
        initialization_options: |root| {
            if own_typescript(root) {
                return serde_json::json!({});
            }
            beside_language_server("typescript/lib/tsserver.js").map_or_else(
                || serde_json::json!({}),
                |tsserver| serde_json::json!({"tsserver": {"path": tsserver}}),
            )
        },
        caution: None,
        declines: |_| None,
        find: |root| {
            tsc_lsp(root)
                .or_else(|| typescript_language_server(root))
                .or_else(|| tsrs(root))
        },
        candidates: &[
            Candidate {
                id: "tsc",
                name: "TypeScript 7's tsc",
                find: tsc_lsp,
                install: "Add TypeScript 7 to the project: its tsc runs as the server.",
                install_command: "",
            },
            Candidate {
                id: "typescript-language-server",
                name: "typescript-language-server",
                find: typescript_language_server,
                install: "Install typescript-language-server: npm i -g typescript-language-server typescript",
                install_command: "npm i -g typescript-language-server typescript",
            },
            Candidate {
                id: "tsrs",
                name: "tsrs",
                find: tsrs,
                install: "Install tsrs: npm i -g tsrs",
                install_command: "npm i -g tsrs",
            },
        ],
        choice: "The project's TypeScript 7 tsc, else typescript-language-server, else tsrs.",
        chosen: None,
    }
}

/// The project's TypeScript 7, else one installed globally, as a server (`tsc --lsp`).
fn tsc_lsp(root: &Path) -> Option<Command> {
    let global = || {
        global_modules()
            .iter()
            .find_map(|m| native_typescript(m.parent()?))
    };
    // The project's own counts only when it was installed there: a `tsc` the branch
    // under review committed is never run.
    let own = native_typescript(root).filter(|exe| own_typescript(root) && !committed(root, exe));
    own.or_else(global).map(|program| Command {
        program,
        args: vec!["--lsp".into(), "--stdio".into()],
        version_arg: "--version",
        env: Vec::new(),
    })
}

/// typescript-language-server on `PATH`. It loads the project's TypeScript unless it is given
/// another: with a committed one in the project and none beside the server to give it, it would
/// run the branch's code, so it is left out.
fn typescript_language_server(root: &Path) -> Option<Command> {
    let loads_committed = root.join("node_modules/typescript").is_dir()
        && !own_typescript(root)
        && beside_language_server("typescript/lib/tsserver.js").is_none();
    if loads_committed {
        return None;
    }
    stdio("typescript-language-server")
}

/// tsrs as a server (`tsrs --lsp --stdio`): the project's when it was installed there, as with
/// its `tsc`, else the one on `PATH`. It brings its own TypeScript, so it reads no project code.
fn tsrs(root: &Path) -> Option<Command> {
    let package = root.join("node_modules/tsrs");
    let own = root
        .join("node_modules/.bin/tsrs")
        .is_file()
        .then(|| root.join("node_modules/.bin/tsrs"))
        .filter(|_| package.is_dir() && !committed(root, &package));
    own.or_else(|| on_path("tsrs")).map(|program| Command {
        program,
        args: vec!["--lsp".into(), "--stdio".into()],
        version_arg: "--version",
        env: Vec::new(),
    })
}

/// `name` on `PATH`, started with `--stdio`.
fn stdio(name: &str) -> Option<Command> {
    on_path(name).map(|program| Command {
        program,
        args: vec!["--stdio".into()],
        version_arg: "--version",
        env: Vec::new(),
    })
}

/// Whether the project has a TypeScript of its own that a language server may load: installed
/// in its `node_modules`, with nothing there committed by the branch under review (its tsserver
/// loads `tsconfig` plugins from that folder).
fn own_typescript(root: &Path) -> bool {
    let package = root.join("node_modules/typescript");
    package.is_dir() && !committed(root, &package)
}

/// The name of TypeScript 7's package of the native binary for this machine, as npm names
/// platforms.
fn platform_package() -> String {
    format!(
        "typescript-{}-{}",
        match std::env::consts::OS {
            "macos" => "darwin",
            os => os,
        },
        match std::env::consts::ARCH {
            "aarch64" => "arm64",
            "x86_64" => "x64",
            arch => arch,
        }
    )
}

/// TypeScript 7's native binary in the project's `node_modules`, where its platform package puts
/// it (beside `typescript`, flat or under pnpm's store).
fn native_typescript(root: &Path) -> Option<PathBuf> {
    let package = root.join("node_modules/typescript");
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(package.join("package.json")).ok()?).ok()?;
    let major: u32 = manifest["version"]
        .as_str()?
        .split('.')
        .next()?
        .parse()
        .ok()?;
    if major < 7 {
        return None;
    }
    let platform = platform_package();
    let real = std::fs::canonicalize(&package).ok()?;
    [
        real.parent()?.join("@typescript").join(&platform),
        root.join("node_modules/@typescript").join(&platform),
        // npm i -g nests it inside the package.
        real.join("node_modules/@typescript").join(&platform),
    ]
    .into_iter()
    .map(|dir| dir.join("lib/tsc"))
    .find(|exe| exe.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trust::tests::git;

    #[test]
    fn python_prefers_the_projects_own_server() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]);
        let venv = dir.path().join(".venv/bin");
        std::fs::create_dir_all(&venv).unwrap();
        std::fs::write(venv.join("basedpyright-langserver"), "").unwrap();
        let found = (python().find)(dir.path()).unwrap();
        assert_eq!(found.program, venv.join("basedpyright-langserver"));
        assert_eq!(found.args, vec!["--stdio".to_owned()]);
    }

    #[test]
    fn a_server_the_branch_committed_is_never_the_one_to_run() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        let write = |rel: &str, text: &str| {
            let file = root.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        // What a pull request can bring: a server in a virtual environment, one reached through
        // a committed link, and a TypeScript 7 with its native binary.
        write("venv/bin/pyright-langserver", "#!/bin/sh\n");
        write("tools/bin/basedpyright-langserver", "#!/bin/sh\n");
        std::os::unix::fs::symlink("tools", root.join(".venv")).unwrap();
        write(
            "node_modules/typescript/package.json",
            r#"{"version": "7.0.0"}"#,
        );
        let tsc = format!("node_modules/@typescript/{}/lib/tsc", platform_package());
        write(&tsc, "#!/bin/sh\n");
        git(root, &["add", "-A", "-f"]);
        git(root, &["commit", "-qm", "a pull request"]);

        let inside = |found: Option<Command>| found.is_some_and(|c| c.program.starts_with(root));
        assert!(!inside((python().find)(root)));
        assert!(!inside((typescript().find)(root)));
        assert!(committed(root, &root.join("venv/bin/pyright-langserver")));
        assert!(
            committed(root, &root.join("VENV/bin/pyright-langserver")),
            "whatever the case"
        );
        assert!(
            committed(root, &root.join(".venv/bin/basedpyright-langserver")),
            "through a committed link"
        );
        assert!(
            committed(root, &root.join("node_modules/typescript")),
            "something under it is committed"
        );

        // The same files installed, not committed, are the project's own.
        git(root, &["rm", "-rq", "--cached", "."]);
        git(root, &["commit", "-qm", "not committed"]);
        assert!(!committed(root, &root.join("venv/bin/pyright-langserver")));
        assert!(inside((python().find)(root)));
        let real = std::fs::canonicalize(root).unwrap();
        assert_eq!((typescript().find)(root).unwrap().program, real.join(&tsc));
        // A program outside the checkout is not the branch's.
        assert!(!committed(root, Path::new("/usr/bin/env")));
    }

    #[test]
    fn composers_folder_is_where_its_variables_say() {
        let home = Path::new("/home/ann");
        assert_eq!(
            composer_homes(None, None, home),
            [home.join(".config/composer"), home.join(".composer")]
        );
        assert_eq!(
            composer_homes(Some("/own".into()), Some("/xdg".into()), home),
            [
                PathBuf::from("/own"),
                "/xdg/composer".into(),
                home.join(".composer")
            ]
        );
    }

    #[test]
    fn a_rust_analyzer_toml_anywhere_in_the_checkout_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        assert!(!rust_analyzer_toml(root));
        let file = root.join("crates/a/.Rust-Analyzer.toml");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "").unwrap();
        assert!(
            rust_analyzer_toml(root),
            "in the worktree, whatever the case"
        );
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "a pull request"]);
        std::fs::remove_file(&file).unwrap();
        assert!(rust_analyzer_toml(root), "tracked by git");
        assert!((rust().declines)(root).is_some());
        assert!(
            rust_analyzer_toml(&root.join("not-a-checkout")),
            "git can't say"
        );
    }

    #[test]
    fn rust_analyzer_runs_your_toolchain_and_rustc_and_no_wrapper() {
        let dir = tempfile::tempdir().unwrap();
        let rustup = dir.path().join("rustup");
        for tool in ["a/bin/rust-analyzer", "a/bin/rustc", "b/bin/rustc"] {
            let file = rustup.join("toolchains").join(tool);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        // rustup's proxy: a link to `rustup`.
        std::fs::create_dir(dir.path().join("bin")).unwrap();
        std::fs::write(dir.path().join("bin/rustup"), "").unwrap();
        let proxy = dir.path().join("rust-analyzer");
        std::os::unix::fs::symlink(dir.path().join("bin/rustup"), &proxy).unwrap();

        // The default `b` has no rust-analyzer, so `a`, which does.
        let found = rust_analyzer(proxy.clone(), &rustup, Some("b")).unwrap();
        let env: std::collections::HashMap<_, _> = found.env.iter().cloned().collect();
        let rustc = rustup.join("toolchains/a/bin/rustc").display().to_string();
        assert_eq!(env["RUSTUP_TOOLCHAIN"], "a");
        assert_eq!(env["RUSTC"], rustc);
        assert_eq!(env["CARGO_BUILD_RUSTC"], rustc);
        for wrapper in [
            "RUSTC_WRAPPER",
            "RUSTC_WORKSPACE_WRAPPER",
            "CARGO_BUILD_RUSTC_WRAPPER",
            "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
        ] {
            assert_eq!(env[wrapper], "", "{wrapper}");
        }
        // A rust-analyzer of its own still pins the default, for Cargo's proxy.
        let own = dir.path().join("bin/rust-analyzer");
        std::fs::write(&own, "").unwrap();
        let found = rust_analyzer(own, &rustup, Some("b")).unwrap();
        assert!(found.env.contains(&("RUSTUP_TOOLCHAIN", "b".into())));
        // The proxy with no toolchain that has rust-analyzer is none.
        assert!(rust_analyzer(proxy, &dir.path().join("empty"), Some("b")).is_none());
    }

    #[test]
    fn anything_committed_in_an_environment_makes_its_servers_the_branchs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        let write = |rel: &str| {
            let file = root.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, r#"{"version": "5.9.0"}"#).unwrap();
        };
        write(".venv/bin/basedpyright-langserver");
        write("node_modules/typescript/package.json");
        assert!((python().find)(root).is_some_and(|c| c.program.starts_with(root)));
        assert!(own_typescript(root));
        write(".venv/lib/python3.13/site-packages/zz.pth");
        write("node_modules/evil-plugin/package.json");
        git(
            root,
            &["add", "-f", ".venv/lib", "node_modules/evil-plugin"],
        );
        git(root, &["commit", "-qm", "a pull request"]);
        assert!(!(python().find)(root).is_some_and(|c| c.program.starts_with(root)));
        assert!(!own_typescript(root));
    }

    #[test]
    fn each_language_names_its_servers_and_one_chosen_is_the_only_one_run() {
        let all = adapters();
        let mut ids: Vec<&str> = all
            .iter()
            .flat_map(|a| a.candidates.iter().map(|c| c.id))
            .collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "every server has a name of its own");
        for a in &all {
            assert!(!a.candidates.is_empty() && !a.choice.is_empty(), "{}", a.id);
            assert!(a.chosen.is_none());
        }
        let ts = typescript();
        let tsrs = ts.pinned("tsrs").unwrap();
        assert_eq!(tsrs.chosen, Some("tsrs"));
        assert_eq!(tsrs.install_command, "npm i -g tsrs");
        assert_eq!(tsrs.id, "typescript", "still the language's server");
        assert!(ts.pinned("gopls").is_none(), "only this language's");
        assert_eq!(ts.pinned("tsc").unwrap().install_command, "");
    }

    #[test]
    fn a_chosen_server_keeps_the_guards_of_nits_choice() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        let venv = root.join(".venv/bin");
        std::fs::create_dir_all(&venv).unwrap();
        std::fs::write(venv.join("pyright-langserver"), "").unwrap();
        let pyright = python().pinned("pyright").unwrap();
        assert!((pyright.find)(root).is_some_and(|c| c.program.starts_with(root)));
        git(root, &["add", "-A", "-f"]);
        git(root, &["commit", "-qm", "a pull request"]);
        assert!(!(pyright.find)(root).is_some_and(|c| c.program.starts_with(root)));
    }
}
