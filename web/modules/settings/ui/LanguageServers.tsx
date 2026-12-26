import { useQuery } from "@tanstack/react-query";
import { type ReactElement, type ReactNode, use, useId, useRef, useState } from "react";
import { siCplusplus, siGo, siOpenjdk, siPhp, siPython, siRuby, siRust, siTypescript, siZig } from "simple-icons";
import { MOVING, stateOf, whyNot } from "~/modules/symbols/ui/IntelStatus";
import { type ReadProviders, useServerSwitch } from "~/modules/symbols/ui/server-controls";
import type { IntelProvider, Language, LanguageServers as Listed } from "~/shared/server/nit";
import { languageServersQuery } from "~/shared/server/query";
import { IClipboardService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { setState } from "~/shared/state/state";
import { Button, IconButton } from "~/ui/Button";
import { Switch } from "~/ui/Field";
import { Check, CheckCircle, Code, Copy, Download, Sparks, WarningCircle, WarningTriangle, Xmark } from "~/ui/icons";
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
  go: siGo,
  java: siOpenjdk,
  php: siPhp,
  python: siPython,
  ruby: siRuby,
  rust: siRust,
  typescript: siTypescript,
  zig: siZig,
};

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

/** A language's name, with what else its server answers for. */
export const nameOf = (language: Pick<Language, "id" | "name">) => NAMES[language.id] ?? language.name;

/** Every server of the list as it stands: each language's, and its linters. */
export const serversOf = (listed: Listed | undefined): IntelProvider[] =>
  (listed?.languages ?? []).flatMap((l) => [l.answering, ...l.linters.map((x) => x.server)].filter((p) => p !== null));

/** Each language's servers, asked again while one is on its way up. */
export function useLanguageServers(review: string | null) {
  const q = useQuery({
    ...languageServersQuery(review),
    refetchInterval: (x) => (serversOf(x.state.data).some((p) => MOVING.has(p.state)) ? 1500 : false),
  });
  const { refetch } = q;
  const read: ReadProviders = async () => serversOf((await refetch()).data);
  return { q, read };
}

/** Opens a language in its drawer over Language servers; null closes it. */
export const openLanguage = (id: string | null) => setState({ settingsPage: "language-servers", settingsLanguage: id });

/** Whether the search is for this language: by its name, its server or its files. */
function useIsFound() {
  const query = use(Find);
  return (name: string, files: string[], server?: string) =>
    !query ||
    `language servers lsp linter definition references hover tree-sitter syntax ${name} ${server ?? ""} ${files.map((f) => `.${f}`).join(" ")}`
      .toLowerCase()
      .includes(query);
}

/**
 * Every language and the server that answers for it: this repository's first, then the others.
 * A row's Settings opens the language in a drawer, where its server is chosen and its linters are added. A
 * server that isn't there is installed under its own row, which shows the command before it runs.
 */
export function LanguageServers() {
  const { review } = useSettingsRepo();
  const [open, setOpen] = useState<string | null>(null);
  const { q, read } = useLanguageServers(review);
  const languages = [...(q.data?.languages ?? [])].sort((a, b) => nameOf(a).localeCompare(nameOf(b)));
  const here = languages.filter((l) => l.inUse);
  const others = languages.filter((l) => !l.inUse);
  const line = (language: Language, isHere: boolean) => (
    <LanguageLine
      key={language.id}
      language={language}
      isHere={isHere}
      isOpen={open === language.id}
      onOpen={(on) => setOpen(on ? language.id : null)}
      read={read}
      review={review}
    />
  );
  return (
    <Page
      title="Language servers"
      about="nit reads every language on its own. A server adds types on hover, implementations and callers; a linter adds its problems."
      action={<RepoPicker />}
    >
      {q.isError ? (
        <Section>
          <Unread label="Language servers" find="lsp language server" onCheck={() => void q.refetch()} />
        </Section>
      ) : !q.data ? (
        <Section>
          <Pending labels={["TypeScript, JavaScript", "Rust", "Python"]} />
        </Section>
      ) : (
        <>
          {here.length ? (
            <Section title="In this repository">
              <Lines>{here.map((l) => line(l, true))}</Lines>
            </Section>
          ) : null}
          <Section
            title={here.length ? "Other languages" : "All languages"}
            about={review ? undefined : "Run nit in a repository to turn its language servers on"}
          >
            <Lines>{others.map((l) => line(l, false))}</Lines>
          </Section>
        </>
      )}
    </Page>
  );
}

export const Lines = ({ children }: { children: ReactNode }) => (
  <div className="divide-y divide-line-soft border-y border-line-soft [&:not(:has([data-row]))]:hidden">{children}</div>
);

/** A language's logo; one you added in config.toml has nit's icon for code. */
export function LanguageIcon({ id, size }: { id: string; size: number }) {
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
  return <Code aria-hidden width={size} height={size} className="shrink-0 text-ink-2" />;
}

/** The server a language has chosen, by its name: nit's choice for none. */
export function chosenName(language: Language, yours: Listed["yours"]) {
  if (!language.chosen) return null;
  return (
    language.servers.find((k) => k.id === language.chosen)?.name ??
    yours.find((s) => s.id === language.chosen)?.name ??
    language.chosen
  );
}

/** One language: the server that answers for it, its state, and its switch or its install. */
function LanguageLine({
  language,
  isHere,
  isOpen,
  onOpen,
  read,
  review,
}: {
  language: Language;
  isHere: boolean;
  isOpen: boolean;
  onOpen: (on: boolean) => void;
  read: ReadProviders;
  review: string | null;
}) {
  const isFound = useIsFound();
  const name = nameOf(language);
  const server = language.answering;
  const program = server?.program ?? PROGRAMS[language.id] ?? null;
  if (!isFound(name, Object.keys(language.files), `${program ?? ""} ${language.chosen ?? ""}`)) return null;
  const linters = language.linters.length;
  const open = (
    <Button size="sm" tone="ghost" aria-label={`${name} settings`} onClick={() => openLanguage(language.id)}>
      Settings
    </Button>
  );
  const title = (
    <button
      type="button"
      onClick={() => openLanguage(language.id)}
      className={`flex min-w-0 rounded-chip text-left outline-none focus-visible:shadow-focus-field ${isHere ? "flex-col" : "items-baseline gap-2"}`}
    >
      <span className="truncate text-body font-medium text-ink">{name}</span>
      <span className="truncate font-mono text-caption text-ink-3">
        {[program ?? language.chosen, server?.version, linters ? `+ ${linters} linter${linters > 1 ? "s" : ""}` : null]
          .filter(Boolean)
          .join(" ")}
      </span>
    </button>
  );
  return server ? (
    <ServerLine
      server={server}
      icon={<LanguageIcon id={language.id} size={isHere ? 18 : 16} />}
      title={title}
      after={open}
      isHere={isHere}
      isOpen={isOpen}
      onOpen={onOpen}
      read={read}
      review={review}
    />
  ) : (
    <div data-row className="px-2 hover:bg-hover">
      <div className={`flex items-center gap-3 ${isHere ? "min-h-14 py-2" : "min-h-9 py-1"}`}>
        <span className="flex w-5 shrink-0 justify-center">
          <LanguageIcon id={language.id} size={isHere ? 18 : 16} />
        </span>
        {title}
        <span className="ml-auto flex shrink-0 items-center gap-1">{open}</span>
      </div>
      {language.problem ? (
        <p className="-mt-1 pb-2.5 pl-8 text-caption text-pretty text-red-ink">{language.problem}</p>
      ) : null}
    </div>
  );
}

/**
 * One server: its icon and title, its state, and its switch or its install, which opens under it.
 * `after` goes at the row's end, after the icons' slots.
 */
export function ServerLine({
  server,
  icon,
  title,
  after,
  isHere,
  isOpen,
  onOpen,
  read,
  review,
}: {
  server: IntelProvider;
  icon: ReactNode;
  title: ReactElement<Record<string, unknown>>;
  after?: ReactNode;
  isHere: boolean;
  isOpen: boolean;
  onOpen: (on: boolean) => void;
  read: ReadProviders;
  review: string | null;
}) {
  const row = useRef<HTMLDivElement>(null);
  const panel = useId();
  const { isOn, flip, install } = useServerSwitch(server, read, review);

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
        <span className="flex w-5 shrink-0 justify-center">{icon}</span>
        <Tooltip side="top" label={server.languages.map((f) => `.${f}`).join(" ")}>
          {title}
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
        {after}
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
