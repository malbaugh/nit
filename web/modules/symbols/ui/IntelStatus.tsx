import { Popover } from "@base-ui/react/popover";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { INTEL_ASKED, type IntelProvider } from "~/shared/server/api";
import { intelStatusQuery } from "~/shared/server/query";
import { Switch } from "~/ui/Field";
import { WarningTriangle } from "~/ui/icons";
import { POPUP } from "~/ui/Menu";
import { statusItem } from "~/ui/marks";
import { Tooltip } from "~/ui/Tooltip";
import { InstallMenu, type ReadProviders, useServerSwitch } from "./server-controls";

/** States that change on their own: the status is asked again until they settle. */
export const MOVING = new Set<IntelProvider["state"]>(["installing", "starting", "loading", "restarting"]);

/** A state in words: for tooltips and screen readers. On screen the dot says it. */
const STATE: Record<IntelProvider["state"], string> = {
  "not-installed": "Not installed",
  installing: "Installing",
  disabled: "Off for this repository",
  idle: "On, starts when first asked",
  starting: "Starting",
  loading: "Loading the project",
  ready: "Ready",
  restarting: "Restarting",
  off: "Stopped",
};

const HOLLOW = "inset-ring inset-ring-ink-3";
const DOT: Record<IntelProvider["state"], string> = {
  "not-installed": HOLLOW,
  installing: "animate-pulse bg-orange",
  disabled: HOLLOW,
  idle: "bg-ink-3",
  starting: "animate-pulse bg-orange",
  loading: "animate-pulse bg-orange",
  ready: "bg-green",
  restarting: "animate-pulse bg-orange",
  off: "bg-red",
};

/**
 * Why a server doesn't run, where its state alone doesn't say: its install failed, it stopped, or it
 * is one of yours whose program isn't there (nit's own have a command that installs them instead).
 */
export const whyNot = (p: IntelProvider): string | null =>
  p.installFailed ?? (p.state === "off" || (p.state === "not-installed" && !p.install) ? (p.note ?? null) : null);

/** Its state in words, which an install that failed is one of. */
export const stateOf = (p: IntelProvider) => (p.installFailed ? "Install failed" : STATE[p.state]);

export const Dot = ({ of }: { of: Pick<IntelProvider, "state" | "installFailed"> }) => (
  <span aria-hidden className={`size-1.5 shrink-0 rounded-full ${of.installFailed ? "bg-red" : DOT[of.state]}`} />
);

/** Languages by the ending of their files, for the ones nit reads the symbols of. */
const LANGUAGE: Record<string, string> = Object.fromEntries(
  Object.entries({
    TypeScript: "ts mts cts",
    "TypeScript JSX": "tsx",
    JavaScript: "js mjs cjs",
    "JavaScript JSX": "jsx",
    Rust: "rs",
    Go: "go",
    Python: "py pyi",
    Ruby: "rb",
    Java: "java",
    Kotlin: "kt kts",
    Swift: "swift",
    C: "c h",
    "C++": "cc cpp cxx hh hpp hxx",
    "C#": "cs",
    PHP: "php",
    Scala: "scala sc",
    Elixir: "ex exs",
    Lua: "lua",
    Zig: "zig",
    Dart: "dart",
    CSS: "css",
    SCSS: "scss",
    HTML: "html htm",
    Vue: "vue",
    Svelte: "svelte",
    JSON: "json jsonc",
    YAML: "yml yaml",
    TOML: "toml",
    Markdown: "md mdx",
    SQL: "sql",
    Shell: "sh bash zsh",
  }).flatMap(([name, endings]) => endings.split(" ").map((e) => [e, name])),
);

/**
 * The open file's language, and what answers go to definition, references and hover in it: a dot
 * for its language server once it has one. Clicked, a popover lists every provider as one row: a
 * dot for its state, its name and version, and a switch to turn it on or off for the repository.
 */
export function IntelStatus({ path }: { path: string | undefined }) {
  const [open, setOpen] = useState(false);
  const status = useQuery({
    ...intelStatusQuery(path),
    // The last file's answer stands until this one's is in: they are mostly the same.
    placeholderData: keepPreviousData,
    // Asked again only while the popover is open or a server is on its way up.
    refetchInterval: (q) => (open || q.state.data?.providers.some((p) => MOVING.has(p.state)) ? 1500 : false),
  });
  const { refetch } = status;
  // A question may have started a server: ask again.
  useEffect(() => {
    const again = () => void refetch();
    window.addEventListener(INTEL_ASKED, again);
    return () => window.removeEventListener(INTEL_ASKED, again);
  }, [refetch]);

  // Not known yet is not "none": nothing is said until it is.
  const isKnown = status.data !== undefined;
  const providers = status.data?.providers ?? [];
  const answering = providers.find((p) => p.id === status.data?.file?.provider);
  // The server that would answer for this file once turned on.
  const ext = path?.slice(path.lastIndexOf(".") + 1).toLowerCase() ?? "";
  const could = providers.find((p) => p.source === "lsp" && p.state === "disabled" && p.languages.includes(ext));

  const read = async () => (await refetch()).data?.providers;

  if (!isKnown) return null;
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger
        title={
          answering
            ? `${answering.name}: ${stateOf(answering).toLowerCase()}${could ? `. ${could.name} server is off for this repository` : ""}${answering.warning ? `. ${answering.warning}` : ""}`
            : "No language servers configured for this file"
        }
        className={statusItem()}
      >
        {/* nit's own reading is always there: only a server has a state worth a dot. */}
        {answering?.source === "lsp" ? <Dot of={answering} /> : null}
        <span className="max-w-40 truncate">{LANGUAGE[ext] ?? (ext && ext.length < 6 ? `.${ext}` : "Text")}</span>
        {answering?.warning ? (
          <WarningTriangle aria-label={answering.warning} width={12} height={12} className="shrink-0 text-orange" />
        ) : null}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="top" align="end" sideOffset={6} collisionPadding={8} className="z-50">
          <Popover.Popup
            className={`max-h-[min(70vh,var(--available-height))] w-[min(320px,calc(100vw-16px))] overflow-y-auto overscroll-y-none p-1 @container ${POPUP}`}
          >
            <div className="flex items-baseline justify-between gap-2 px-2 pt-1 pb-1 text-micro text-ink-3">
              <Popover.Title className="shrink-0 font-medium">Language servers</Popover.Title>
              <span className="@max-[200px]:hidden">this repository</span>
            </div>
            <ul>
              {providers.map((p) => (
                <ServerRow key={p.id} server={p} isAnswering={p.id === answering?.id} read={read} />
              ))}
            </ul>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** One language server: a dot for its state, its name and version, and its switch or its install. */
function ServerRow({
  server: p,
  isAnswering,
  read,
}: {
  server: IntelProvider;
  isAnswering: boolean;
  read: ReadProviders;
}) {
  const isMissing = p.state === "installing" || p.state === "not-installed";
  const why = whyNot(p);
  const said = why ? `${stateOf(p)}: ${why}` : stateOf(p);
  const caution = [p.warning, p.caution].filter(Boolean).join(" ");
  return (
    <li className="relative rounded-control px-2">
      {/* The one answering for the open file. */}
      {isAnswering ? <span aria-hidden className="absolute inset-y-1.5 left-0 w-0.5 bg-accent" /> : null}
      <div className="flex h-7 min-w-0 items-center gap-2 text-body">
        <Tooltip
          side="top"
          label={[said, p.program, p.languages.map((l) => (p.source === "lsp" ? `.${l}` : l)).join(" ")]
            .filter(Boolean)
            .join(" · ")}
        >
          <span className="flex min-w-0 items-center gap-2">
            <Dot of={p} />
            <span className={`truncate ${isMissing ? "text-ink-3" : "text-ink"}`}>{p.name}</span>
            <span className="sr-only">{said}</span>
          </span>
        </Tooltip>
        {p.version ? <span className="shrink-0 font-mono text-micro text-ink-3 tabular-nums">{p.version}</span> : null}
        {/* A server that evaluates the branch's own build files says so before it's on;
                          one whose answers the checkout spoils says why. */}
        {caution ? (
          <Tooltip side="top" label={caution}>
            <span role="img" aria-label={caution} className="flex shrink-0 text-orange">
              <WarningTriangle width={12} height={12} />
            </span>
          </Tooltip>
        ) : null}
        <span className="ml-auto flex shrink-0 items-center">
          {p.source === "lsp" ? <ServerSwitch server={p} read={read} /> : null}
        </span>
      </div>
    </li>
  );
}

/** Turns a server on or off, or offers its install. */
function ServerSwitch({ server: p, read }: { server: IntelProvider; read: ReadProviders }) {
  const { isOn, flip, install } = useServerSwitch(p, read);
  if (p.state === "installing")
    return (
      <span aria-hidden className="text-caption text-ink-3">
        {STATE.installing}
      </span>
    );
  if (p.state === "not-installed") return <InstallMenu server={p} onInstall={() => install()} className="size-6" />;
  return (
    <Switch
      on={isOn}
      onChange={flip}
      label={`${p.name} server for this repository${p.caution ? `. ${p.caution}` : ""}`}
    />
  );
}
