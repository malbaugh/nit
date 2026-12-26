import { useQuery } from "@tanstack/react-query";
import { type ReactNode, use, useId, useRef, useState } from "react";
import {
  siCplusplus,
  siCss,
  siGnubash,
  siGo,
  siOpenjdk,
  siPhp,
  siPython,
  siRuby,
  siRust,
  siTypescript,
  siZig,
} from "simple-icons";
import { MOVING, stateOf, whyNot } from "~/modules/symbols/ui/IntelStatus";
import { type ReadProviders, useServerSwitch } from "~/modules/symbols/ui/server-controls";
import type { IntelProvider } from "~/shared/server/nit";
import { languagesQuery } from "~/shared/server/query";
import { IClipboardService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { Button, IconButton } from "~/ui/Button";
import { Switch } from "~/ui/Field";
import {
  Check,
  CheckCircle,
  Code,
  Copy,
  Database,
  Download,
  Sparks,
  WarningCircle,
  WarningTriangle,
  Xmark,
} from "~/ui/icons";
import { Spinner } from "~/ui/marks";
import { Tooltip } from "~/ui/Tooltip";
import { Unread } from "./controls/CheckAgain";
import { About, Find, Page, Pending, RepoPicker, Section, useSettingsRepo } from "./controls/layout";

/** Simple Icons' own C# logo, from 12.4.0: later releases leave it out. */
const C_SHARP = {
  path: "M1.194 7.543v8.913c0 1.103.588 2.122 1.544 2.674l7.718 4.456a3.086 3.086 0 0 0 3.088 0l7.718-4.456a3.087 3.087 0 0 0 1.544-2.674V7.543a3.084 3.084 0 0 0-1.544-2.673L13.544.414a3.086 3.086 0 0 0-3.088 0L2.738 4.87a3.085 3.085 0 0 0-1.544 2.673Zm5.403 2.914v3.087a.77.77 0 0 0 .772.772.773.773 0 0 0 .772-.772.773.773 0 0 1 1.317-.546.775.775 0 0 1 .226.546 2.314 2.314 0 1 1-4.631 0v-3.087c0-.615.244-1.203.679-1.637a2.312 2.312 0 0 1 3.274 0c.434.434.678 1.023.678 1.637a.769.769 0 0 1-.226.545.767.767 0 0 1-1.091 0 .77.77 0 0 1-.226-.545.77.77 0 0 0-.772-.772.771.771 0 0 0-.772.772Zm12.35 3.087a.77.77 0 0 1-.772.772h-.772v.772a.773.773 0 0 1-1.544 0v-.772h-1.544v.772a.773.773 0 0 1-1.317.546.775.775 0 0 1-.226-.546v-.772H12a.771.771 0 1 1 0-1.544h.772v-1.543H12a.77.77 0 1 1 0-1.544h.772v-.772a.773.773 0 0 1 1.317-.546.775.775 0 0 1 .226.546v.772h1.544v-.772a.773.773 0 0 1 1.544 0v.772h.772a.772.772 0 0 1 0 1.544h-.772v1.543h.772a.776.776 0 0 1 .772.772Zm-3.088-2.315h-1.544v1.543h1.544v-1.543Z",
};

/** Each language's own logo, as one path in the text's colour. */
const LOGOS: Record<string, { path: string }> = {
  cpp: siCplusplus,
  csharp: C_SHARP,
  css: siCss,
  go: siGo,
  java: siOpenjdk,
  php: siPhp,
  python: siPython,
  ruby: siRuby,
  rust: siRust,
  shell: siGnubash,
  typescript: siTypescript,
  zig: siZig,
};

/** The languages nit reads that no language server is run for, by the names the server gives its grammars. */
const ALONE: Record<string, string> = { css: "CSS", shell: "Shell", sql: "SQL" };
/** Servers that answer for more than the language they are named after. */
const NAMES: Record<string, string> = { typescript: "TypeScript, JavaScript", cpp: "C, C++" };
/** What the install command of each gets you, while there is no program to name. */
const PROGRAMS: Record<string, string> = {
  cpp: "clangd",
  csharp: "csharp-ls",
  go: "gopls",
  java: "jdtls",
  php: "phpactor",
  python: "basedpyright",
  ruby: "solargraph",
  rust: "rust-analyzer",
  typescript: "typescript-language-server",
  zig: "zls",
};

const nameOf = (server: IntelProvider) => NAMES[server.id] ?? server.name;

/** Whether the search is for this language: by its name, its server or its files. */
function useIsFound() {
  const query = use(Find);
  return (name: string, files: string[], server?: string) =>
    !query ||
    `languages lsp server definition references hover tree-sitter syntax ${name} ${server ?? ""} ${files.map((f) => `.${f}`).join(" ")}`
      .toLowerCase()
      .includes(query);
}

/**
 * The languages nit reads and the language server each can have: this repository's first, then the
 * others, then those nit reads alone. A server that isn't there is installed under its own row,
 * which shows the command before it runs.
 */
export function Languages() {
  const { review } = useSettingsRepo();
  const [open, setOpen] = useState<string | null>(null);
  const q = useQuery({
    ...languagesQuery(review),
    // Asked again while a server is on its way up.
    refetchInterval: (x) => (x.state.data?.providers.some((p) => MOVING.has(p.state)) ? 1500 : false),
  });
  const { refetch } = q;
  const read = async () => (await refetch()).data?.providers;
  const servers = (q.data?.providers ?? [])
    .filter((p) => p.source === "lsp")
    .sort((a, b) => nameOf(a).localeCompare(nameOf(b)));
  const here = servers.filter((p) => p.inUse !== false);
  const others = servers.filter((p) => p.inUse === false);
  const line = (server: IntelProvider, isHere: boolean) => (
    <ServerLine
      key={server.id}
      server={server}
      isHere={isHere}
      isOpen={open === server.id}
      onOpen={(on) => setOpen(on ? server.id : null)}
      read={read}
      review={review}
    />
  );
  return (
    <Page
      title="Languages"
      about="nit reads all of these on its own. A language server adds types on hover, implementations and callers."
      action={<RepoPicker />}
    >
      {q.isError ? (
        <Section>
          <Unread label="Languages" find="lsp language server" onCheck={() => void q.refetch()} />
        </Section>
      ) : !q.data ? (
        <Section>
          <Pending labels={["TypeScript, JavaScript", "Rust", "Python"]} />
        </Section>
      ) : (
        <>
          {here.length ? (
            <Section title="In this repository">
              <Lines>{here.map((p) => line(p, true))}</Lines>
            </Section>
          ) : null}
          <Section
            title={here.length ? "Other languages" : "All languages"}
            about={review ? undefined : "Run nit in a repository to turn its language servers on"}
          >
            <Lines>{others.map((p) => line(p, false))}</Lines>
          </Section>
          <Section title="Read by nit alone">
            <Alone reading={q.data.providers.find((p) => p.source === "tree-sitter")} />
          </Section>
        </>
      )}
    </Page>
  );
}

const Lines = ({ children }: { children: ReactNode }) => (
  <div className="divide-y divide-line-soft border-y border-line-soft [&:not(:has([data-row]))]:hidden">{children}</div>
);

/** A language's logo. SQL has none, and one you added in config.toml has nit's icon for code. */
function LanguageIcon({ id, size }: { id: string; size: number }) {
  const logo = LOGOS[id];
  if (logo)
    return (
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        width={size}
        height={size}
        className="shrink-0 fill-current text-ink-2"
      >
        <path d={logo.path} />
      </svg>
    );
  const Icon = id === "sql" ? Database : Code;
  return <Icon aria-hidden width={size} height={size} className="shrink-0 text-ink-2" />;
}

function Alone({ reading }: { reading: IntelProvider | undefined }) {
  const isFound = useIsFound();
  const found = Object.entries(ALONE)
    .map(([id, name]) => ({ id, name, files: reading?.extensions?.[id] ?? [] }))
    .filter((l) => isFound(l.name, l.files));
  if (!found.length) return null;
  return (
    <ul data-row className="flex flex-wrap gap-x-5 gap-y-1 border-t border-line-soft px-2 pt-2.5">
      {found.map((l) => (
        <li key={l.id} className="flex items-center gap-2 text-body text-ink-2">
          <LanguageIcon id={l.id} size={16} />
          {l.name}
        </li>
      ))}
    </ul>
  );
}

/** One language: its server's name and state, and its switch or its install, which opens under it. */
function ServerLine({
  server,
  isHere,
  isOpen,
  onOpen,
  read,
  review,
}: {
  server: IntelProvider;
  isHere: boolean;
  isOpen: boolean;
  onOpen: (on: boolean) => void;
  read: ReadProviders;
  review: string | null;
}) {
  const row = useRef<HTMLDivElement>(null);
  const panel = useId();
  const isFound = useIsFound();
  const { isOn, flip, install } = useServerSwitch(server, read, review);
  const name = nameOf(server);
  const program = server.program ?? PROGRAMS[server.id] ?? null;
  if (!isFound(name, server.languages, program ?? "")) return null;

  const state = stateOf(server);
  const isMissing = server.state === "not-installed";
  const failed = isMissing ? server.installFailed : null;
  const isAsking = isMissing && server.install !== null && (isOpen || !!failed);
  // Said until it is on: what turning it on lets run. What makes its answers poor is said always.
  const risk = server.enabled ? null : server.caution;
  // The open install says these in full, beside the button that runs it.
  const caution = isAsking ? "" : [risk, server.warning].filter(Boolean).join(" ");
  // Why it stopped, or why one of yours isn't there. A failed install says it beside its command.
  const why = failed ? null : whyNot(server);
  const start = () => {
    onOpen(false);
    install({ turnOn: review !== null, saysWhy: () => row.current?.isConnected ?? false });
  };

  return (
    <div ref={row} data-row className="group/line px-2 hover:bg-hover">
      <div className={`flex items-center gap-3 ${isHere ? "min-h-14 py-2" : "min-h-9 py-1"}`}>
        <span className="flex w-5 shrink-0 justify-center">
          <LanguageIcon id={server.id} size={isHere ? 18 : 16} />
        </span>
        <Tooltip side="top" label={server.languages.map((f) => `.${f}`).join(" ")}>
          <span className={`flex min-w-0 ${isHere ? "flex-col" : "items-baseline gap-2"}`}>
            <span className="truncate text-body font-medium text-ink">{name}</span>
            {program ? (
              <span className="truncate font-mono text-caption text-ink-3">
                {[program, server.version].filter(Boolean).join(" ")}
              </span>
            ) : null}
          </span>
        </Tooltip>
        {/* Each icon has a slot as wide as the switch, so they line up from row to row. */}
        <span className="ml-auto flex shrink-0 items-center gap-1 *:flex *:w-7.5 *:shrink-0 *:justify-center">
          {caution ? (
            <span>
              <About label={`the ${server.name} server`} doc={caution} mark="caution" />
            </span>
          ) : null}
          {server.forAgent ? (
            <Tooltip side="top" label="Started for the agent's tools in this review. It stays off for the repository.">
              <span role="img" aria-label="Started for the agent" className="text-ink-3">
                <Sparks width={14} height={14} />
              </span>
            </Tooltip>
          ) : null}
          {isMissing && server.install && !failed ? (
            <IconButton
              label={isOpen ? "Cancel" : `Install the ${server.name} server`}
              side="top"
              aria-expanded={isOpen}
              aria-controls={isOpen ? panel : undefined}
              onClick={() => onOpen(!isOpen)}
            >
              {isOpen ? <Xmark width={16} height={16} /> : <Download width={16} height={16} />}
            </IconButton>
          ) : (
            <ServerState server={server} />
          )}
          {isMissing || server.state === "installing" ? null : (
            <Switch
              on={isOn}
              disabled={review === null}
              onChange={flip}
              label={`${server.name} server for this repository, ${state}${server.caution ? `. ${server.caution}` : ""}`}
            />
          )}
        </span>
      </div>
      {isAsking && server.install ? (
        <div id={panel} className="pb-3 pl-8">
          {failed ? (
            <p role="alert" className="pb-1.5 text-caption text-pretty text-red-ink">
              {failed}
            </p>
          ) : null}
          <InstallCommand command={server.install} onRun={start} isAgain={!!failed} />
          <Note text={server.warning} />
          <Note text={risk} />
        </div>
      ) : (
        <div className="-mt-1 pb-2.5 pl-8 empty:hidden">
          {why ? <p className="text-caption text-pretty text-ink-2">{why}</p> : null}
        </div>
      )}
    </div>
  );
}

/** A server's state as an icon, its words in the tooltip. Off, and on but idle, are said by the switch. */
function ServerState({ server }: { server: IntelProvider }) {
  const state = stateOf(server);
  const icon = MOVING.has(server.state) ? (
    <Spinner />
  ) : server.state === "ready" ? (
    <CheckCircle width={16} height={16} className="text-green" />
  ) : server.state === "off" || server.state === "not-installed" ? (
    <WarningCircle width={16} height={16} className="text-red" />
  ) : null;
  if (!icon) return null;
  return (
    <Tooltip side="top" label={state}>
      <span role="img" aria-label={state} className="h-7 items-center">
        {icon}
      </span>
    </Tooltip>
  );
}

/** What installs a server, to read before it runs: run it here, or copy it. */
function InstallCommand({ command, onRun, isAgain }: { command: string; onRun: () => void; isAgain: boolean }) {
  const clipboard = useService(IClipboardService);
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex items-center gap-1.5 rounded-control bg-canvas py-1 pr-1 pl-2.5">
      <code className="min-w-0 flex-1 font-mono text-caption text-ink-2 wrap-anywhere">{command}</code>
      <IconButton
        label={copied ? "Copied" : "Copy the command"}
        size="sm"
        side="top"
        onClick={async () => setCopied(await clipboard.write(command))}
      >
        {copied ? <Check width={14} height={14} /> : <Copy width={14} height={14} />}
      </IconButton>
      <Button size="sm" tone="primary" onClick={onRun}>
        {isAgain ? "Try again" : "Run it"}
      </Button>
    </div>
  );
}

/** What to know before turning a server on. */
const Note = ({ text }: { text: string | null | undefined }) =>
  text ? (
    <p className="mt-1.5 flex gap-1.5 text-caption text-pretty text-ink-3">
      <WarningTriangle aria-hidden width={14} height={14} className="mt-px shrink-0 text-orange" />
      {text}
    </p>
  ) : null;
