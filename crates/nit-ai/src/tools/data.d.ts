// Written by `cargo test -p nit-ai data_d_ts` from crates/nit-ai/src/tools: change the Rust, never this file.

/**
 * One declaration the change alters that lines outside the change use.
 */
export type Altered = {
  name: string;
  /**
   * "function", "class", "method"…
   */
  kind: string;
  path: string;
  line: number;
  /**
   * It was there before the change and isn't now.
   */
  removed: boolean;
  /**
   * Uses on lines the change doesn't touch, and the files they are in.
   */
  uses: number;
  files: number;
  /**
   * Another declaration has this name, and no import settled which: some uses may be its.
   */
  ambiguous: boolean;
  /**
   * A language server found the uses, not their name.
   */
  exact: boolean;
  /**
   * A SQL declaration's uses: lines of SQL and string literals that name it.
   */
  byString: boolean;
  /**
   * What changed: "signature", "returns", "throws", "literal", "body".
   */
  change: Array<string>;
  /**
   * For a changed thrown value, return or string: what reads each value it altered.
   */
  readers: Array<Readers>;
  /**
   * Its uses; none for a change only inside its body, which can't break them.
   */
  places: Array<Place>;
};

/**
 * A line a check flags.
 */
export type Annotation = {
  /**
   * The check's name.
   */
  check: string;
  path: string;
  start: number;
  end: number;
  /**
   * "failure", "warning" or "notice".
   */
  level: string;
  title: string | null;
  message: string;
};

/**
 * A new file dated before the base branch's newest in its folder.
 */
export type Backdated = {
  path: string;
  /**
   * The base branch's newest in the folder, by its name.
   */
  newest: string;
  /**
   * The base branch.
   */
  base: string;
};

/**
 * A name's uses by nit's reading, standing in for its callers.
 */
export type ByName = {
  /**
   * Why no language server's answer: "the language server is still loading", "no language
   * server is on for this file", "the language server sees none".
   */
  why: string;
  /**
   * In files of the declaration's language, the declaration left out, calls first.
   */
  uses: Uses;
  /**
   * How many uses in files of another language were left out.
   */
  leftOut: number;
};

/**
 * Who calls a function: `symbol`'s `callers`.
 */
export type Callers = {
  /**
   * A language server answered: `places` are exact.
   */
  exact: boolean;
  /**
   * The callers the language server found.
   */
  places: Array<Place>;
  /**
   * With no language server, or one that found none while code elsewhere calls the name:
   * its uses by nit's reading instead, and why.
   */
  byName?: ByName;
};

/**
 * A line a hunk removes or adds.
 */
export type ChangedLine = {
  /**
   * It is added; else removed.
   */
  added: boolean;
  /**
   * Its number in the file as it is now when added, as it was when removed.
   */
  line: number;
  text: string;
  /**
   * The tokens that changed, as `[column, length]` in UTF-16 units; none when the whole line
   * did, or nit can't tell.
   */
  tokens: Array<[number, number]>;
};

/**
 * One check of the pull request's head commit.
 */
export type Check = {
  name: string;
  /**
   * "failure", "pending", "success" or "neutral".
   */
  state: string;
  summary: string | null;
  url: string | null;
};

/**
 * CI as `checks` answers it: the pull request's checks and the lines they flag, the errors the
 * change introduces by the language servers here, and the security scanners' scan.
 */
export type Ci = {
  /**
   * nit can read a pull request on GitHub for this branch: without one there is no CI.
   */
  pullRequest: boolean;
  /**
   * The checks of the pull request's head commit.
   */
  checks: Array<Check>;
  /**
   * The lines the checks flag, without the runner's notes about itself.
   */
  annotations: Array<Annotation>;
  /**
   * The errors the change introduces, as the language servers here see them.
   */
  introduced: Introduced | null;
  /**
   * The security scanners' scan of the changed files, where they scan.
   */
  security: SecurityScan | null;
};

/**
 * One declaration of a file, and the lines it spans.
 */
export type Declaration = {
  name: string;
  /**
   * "function", "class", "method", "type"…
   */
  kind: string;
  line: number;
  endLine: number;
};

/**
 * Where a name is declared: `symbol`'s `definition`.
 */
export type Definition = {
  places: Array<Place>;
  /**
   * A language server said so; else it is nit's own reading of imports and syntax.
   */
  exact: boolean;
};

/**
 * The change, file by file: `diff`.
 */
export type Diff = {
  /**
   * With no `at`, every file the change touches, in the order to read them (migrations and
   * the files impact lists first, tests and docs last), without their changes; with `at`, the
   * files asked for, each with its changes.
   */
  files: Array<FileChange>;
};

/**
 * Where a definition is.
 */
export type Earlier = {
  path: string;
  line: number;
};

/**
 * One file of the change.
 */
export type FileChange = {
  path: string;
  /**
   * "changed", "new", "deleted" or "renamed"; "unchanged" for a file the change doesn't touch.
   */
  status: string;
  /**
   * The path a renamed file had.
   */
  from?: string;
  /**
   * How many lines it adds and removes.
   */
  added: number;
  removed: number;
  /**
   * Asked for by `at`: its changes, hunk by hunk.
   */
  hunks?: Array<Hunk>;
  /**
   * Asked for by `at`: blocks that only moved, unchanged, which the hunks leave out.
   */
  moves?: Array<Moved>;
  /**
   * Asked for by `at`, in a migration: the SQL functions and views it restates.
   */
  restated?: Array<Restated>;
  /**
   * nit compared it by syntax: formatting and moved blocks are set aside, and the tokens
   * that changed marked. Else every changed line is in its hunks as it is.
   */
  bySyntax?: boolean;
};

/**
 * Lines of a file: `read` of a path with lines.
 */
export type FileLines = {
  /**
   * The file, from the checkout's top.
   */
  path: string;
  /**
   * The lines asked for that the file has, in order: none for a range past its end.
   */
  lines: Array<Line>;
  /**
   * How many lines the file has.
   */
  total: number;
  /**
   * A guideline file, which the pull request may have rewritten, is read as the base branch
   * has it: the branch.
   */
  base?: string;
};

/**
 * Files found by name: `search` with `files`.
 */
export type FilesFound = {
  /**
   * Recently used and changed files first.
   */
  files: Array<FoundFile>;
};

/**
 * A file an agent's search for file names found.
 */
export type FoundFile = {
  path: string;
  /**
   * What git says of it: "clean", "modified", "untracked"…
   */
  status: string;
};

/**
 * A guideline file as the project's rules say it: `guideline`.
 */
export type Guideline = {
  path: string;
  /**
   * None when no guideline at `path` applies to this change.
   */
  text: string | null;
};

/**
 * One line an agent's text search found.
 */
export type Hit = {
  path: string;
  line: number;
  /**
   * The line, trimmed and cut at 200 characters.
   */
  text: string;
  /**
   * The line declares what it matched.
   */
  definition: boolean;
  /**
   * Of several texts searched for at once, the ones this line holds.
   */
  holds?: Array<string>;
};

/**
 * One hunk of a file's diff.
 */
export type Hunk = {
  /**
   * Its first and last line in the file as it is now.
   */
  start: number;
  end: number;
  /**
   * The kinds of formatting its other changes only are: "layout", "commas", "imports",
   * "formatting".
   */
  formatting: Array<string>;
  /**
   * Its real changes, each one's removed lines then its added ones, moved lines left out.
   */
  lines: Array<ChangedLine>;
};

/**
 * What a change can break: `impact`.
 */
export type Impact = {
  /**
   * New files dated before the base branch's newest in their folder: a migration that runs
   * out of order, or never.
   */
  backdated: Array<Backdated>;
  /**
   * The declarations the change alters that code outside it uses: removed and exact first,
   * then by how many uses.
   */
  symbols: Array<Altered>;
  /**
   * Declarations the change alters that nothing outside it uses.
   */
  quiet: Array<Quiet>;
  /**
   * Calls the change replaced in several places that lines it didn't touch still make.
   */
  oldForms: Array<OldForm>;
  /**
   * The change touches more declarations than nit asked about.
   */
  truncated: boolean;
};

/**
 * The errors the change introduces, as the language servers here see them.
 */
export type Introduced = {
  /**
   * Why the servers' errors can't be judged the change's, when they can't (the packages
   * aren't installed here, or its imports don't resolve): then nothing else is said.
   */
  cantTell?: string;
  errors: Array<IntroducedError>;
  /**
   * Errors in these files on neither a changed line nor a use of a changed name: not the
   * change's.
   */
  other: number;
  /**
   * Files the servers said nothing on in time: not clean, unknown.
   */
  unanswered: Array<string>;
  /**
   * How many files the servers answered for.
   */
  answered: number;
  /**
   * Servers loading, off, or that couldn't answer.
   */
  notes: Array<string>;
};

/**
 * An error that is the change's.
 */
export type IntroducedError = {
  path: string;
  line: number;
  message: string;
  /**
   * Why it is the change's: "changed", on a line the change touched; "use", at a use of
   * `name`, which the change altered.
   */
  rule: string;
  name?: string;
};

/**
 * One line of a file, by its number.
 */
export type Line = {
  line: number;
  text: string;
};

/**
 * A block that only moved: its first and last line before, and after.
 */
export type Moved = {
  from: [number, number];
  to: [number, number];
};

/**
 * A call the change replaced in several places, that lines it didn't touch still make.
 */
export type OldForm = {
  /**
   * The name called before, and after.
   */
  old: string;
  new: string;
  /**
   * How many places the change replaced it in, and how many lines it left calling it.
   */
  replaced: number;
  left: number;
  places: Array<Place>;
};

/**
 * A file's declarations: `read` of a path with no lines.
 */
export type Outline = {
  path: string;
  /**
   * None when nit can't read the file: it isn't in the working tree, or nit has no grammar
   * for it.
   */
  declarations: Array<Declaration> | null;
};

/**
 * A dependency's own source: `source`.
 */
export type Package = {
  name: string;
  /**
   * Empty when nit can't tell.
   */
  version: string;
  /**
   * "npm", "cargo", "go" or "pypi".
   */
  ecosystem: string;
  /**
   * nit fetched it from its repository; else it is the copy installed here.
   */
  fetched: boolean;
  /**
   * Where it is on this machine.
   */
  dir: string;
  /**
   * Something to know first: the version is a guess, or the clone isn't at its tag.
   */
  note?: string;
  /**
   * With `find`: the lines that hold it.
   */
  found?: Array<SourceLine>;
  /**
   * With `at`: the file's lines.
   */
  lines?: FileLines;
  /**
   * With neither: its folders (with `/`) and files.
   */
  top?: Array<string>;
};

/**
 * A place in the code: `path:line`, what is there, and whether the change touches it.
 */
export type Place = {
  path: string;
  line: number;
  /**
   * The line, trimmed.
   */
  text: string;
  /**
   * The change touches this line.
   */
  changed: boolean;
  /**
   * What it is when nit knows: "definition" for a declaration.
   */
  kind?: string;
  /**
   * A declaration's first lines, from its own.
   */
  snippet?: string;
};

/**
 * A declaration the change alters that nothing outside it uses.
 */
export type Quiet = {
  name: string;
  kind: string;
  path: string;
  line: number;
  removed: boolean;
};

/**
 * What reads one value a declaration's change altered.
 */
export type Readers = {
  /**
   * The value: "status 429", "\"Rate limit exceeded\"", "application/json", a class.
   */
  what: string;
  /**
   * How many lines read it.
   */
  uses: number;
  places: Array<Place>;
};

/**
 * A SQL function or view a migration restates.
 */
export type Restated = {
  name: string;
  /**
   * Its first and last line in the migration.
   */
  line: number;
  end: number | null;
  /**
   * The definition it replaces; none when it is new.
   */
  earlier: Earlier | null;
  /**
   * A definition dated after this file overrides it: where that one ran, this one doesn't
   * take effect, and `diff` is against that one.
   */
  overridden: boolean;
  /**
   * The lines that differ from `earlier`, as a diff (old line numbers -, new +); empty when
   * it restates it unchanged.
   */
  diff: string;
  /**
   * How many more lines of difference there are than `diff` shows.
   */
  cut: number;
};

/**
 * One scanner's run in a review's scan.
 */
export type ScannerRun = {
  /**
   * `trivy`, `gitleaks`; a plugin's `<plugin>.<id>`; GitHub's `dependabot` and
   * `code-scanning`. Each finding names its scanner by it.
   */
  id: string;
  /**
   * What the page calls it: `Trivy`, `Dependabot`.
   */
  name: string;
  source: ScannerSource;
  state: ScannerState;
  /**
   * How long it took, once it ended.
   */
  tookMs: number | null;
  /**
   * Its findings in the changed files.
   */
  found: number;
  /**
   * `failed`, `no_access`, `disabled`: what went wrong, in plain words.
   */
  error: string | null;
  /**
   * The way out, as a command to run: `missing`, the one that installs it; `no_access`, the
   * one that gives your sign-in the scope.
   */
  fix: string | null;
  /**
   * Where to read more: how to install it, or the page that turns GitHub's alerts on.
   */
  link: string | null;
};

/**
 * Where a scanner comes from.
 */
export type ScannerSource = "nit" | "plugin" | "github";

export type ScannerState = "off" | "missing" | "needs_database" | "running" | "done" | "failed" | "no_access" | "disabled";

/**
 * One thing a scanner found, on the lines it names.
 */
export type SecurityFinding = {
  /**
   * The scanner that found it, by its id.
   */
  scanner: string;
  path: string;
  line: number;
  end: number;
  severity: SecurityLevel;
  /**
   * Its rule: a CVE, a secret's kind, a misconfiguration's id.
   */
  rule: string;
  title: string;
  /**
   * Where it's explained, when the scanner says.
   */
  url: string | null;
};

export type SecurityLevel = "critical" | "high" | "medium" | "low";

/**
 * The review's security scan, as the page shows it: every scanner nit knows or a plugin adds,
 * each with how its run stands, GitHub's alerts beside them, and what they found together.
 */
export type SecurityScan = {
  /**
   * Counts each change to the review's scan, from when the server started in ms since 1970:
   * news can pass the answer that started it, and the page keeps the later one.
   */
  seq: number;
  /**
   * The patch and settings it was for: a scan for another patch is an old one.
   */
  key: string;
  /**
   * When it started, in ms since the epoch.
   */
  startedAt: number;
  /**
   * Each scanner, in the order Settings lists them.
   */
  scanners: Array<ScannerRun>;
  /**
   * What they found in the changed files (in every file with `[security] everything`), worst
   * first.
   */
  findings: Array<SecurityFinding>;
  /**
   * Findings in files the change doesn't touch, not listed.
   */
  outside: number;
};

/**
 * Code found by its shape: `search` with `pattern`.
 */
export type Shaped = {
  pattern: string;
  /**
   * The places with the shape.
   */
  places: Array<Place>;
  /**
   * The languages the pattern was read as.
   */
  langs: Array<string>;
  /**
   * How many files that could hold it were read.
   */
  parsed: number;
  /**
   * More places have the shape than are listed.
   */
  more: boolean;
};

/**
 * A line of a package's source that holds the text searched for.
 */
export type SourceLine = {
  /**
   * The file, from the package's top.
   */
  path: string;
  line: number;
  /**
   * The line, trimmed and cut at 200 characters.
   */
  text: string;
};

/**
 * How many lines, and in how many files, held one of several texts searched for at once.
 */
export type Tally = {
  text: string;
  lines: number;
  files: number;
};

/**
 * What a search of the text found: `search` with `find`.
 */
export type TextFound = {
  /**
   * A quoted text found nowhere as written is searched for as code may quote it instead: the
   * text the lines were found for, when it was one of those.
   */
  requoted?: string;
  hits: Array<Hit>;
  /**
   * For several texts at once, each one's tally, those found nowhere included.
   */
  tallies?: Array<Tally>;
  /**
   * More lines matched than the search lists.
   */
  more: boolean;
  /**
   * Why the regular expression didn't compile, when it didn't: the text was searched as it is.
   */
  regexError?: string;
};

/**
 * A name's type and docs: `symbol`'s `type`.
 */
export type TypeDocs = {
  /**
   * As the language server writes it.
   */
  markdown?: string;
  /**
   * Why there is none, when the language server is why.
   */
  why?: string;
};

/**
 * A name's uses in code, not comments or strings: `symbol`'s `uses`.
 */
export type Uses = {
  /**
   * On lines the change touches.
   */
  changed: Array<Place>;
  /**
   * Elsewhere.
   */
  untouched: Array<Place>;
  /**
   * The same text in files nit has no grammar for, not checked to be the same thing.
   */
  text: Array<Place>;
  /**
   * There are more than nit lists.
   */
  truncated: boolean;
};

/**
 * Each tool's data, by its name. `notes`: what the answer came with (a language server
 * loading or off, a line moved to where the name is) and why a part that failed did.
 */
export type ToolData = {
  impact: (Impact) & { notes: string[] };
  diff: (Diff) & { notes: string[] };
  read: (FileLines | Outline) & { notes: string[] };
  symbol: ({ definition?: Definition; uses?: Uses; callers?: Callers; type?: TypeDocs }) & { notes: string[] };
  search: (TextFound | FilesFound | Shaped) & { notes: string[] };
  checks: (Ci) & { notes: string[] };
  source: (Package) & { notes: string[] };
  guideline: (Guideline) & { notes: string[] };
};
