import { Popover } from "@base-ui/react/popover";
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, use, useRef, useState } from "react";
import { siCplusplus, siGo, siOpenjdk, siPhp, siPython, siRuby, siRust, siTypescript, siZig } from "simple-icons";
import { MOVING, stateOf, whyNot } from "~/modules/symbols/ui/IntelStatus";
import { type ReadProviders, useServerSwitch } from "~/modules/symbols/ui/server-controls";
import { reasonOf } from "~/shared/server/answers";
import type { IntelProvider, Language, LanguageServers as Listed } from "~/shared/server/nit";
import { languageServersQuery } from "~/shared/server/query";
import { IClipboardService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { setState } from "~/shared/state/state";
import { Button, IconButton } from "~/ui/Button";
import { Switch } from "~/ui/Field";
import { Check, Code, Copy, Download, Sparks, WarningTriangle } from "~/ui/icons";
import { POPUP } from "~/ui/Menu";
import { SidePanel, SidePanelBody } from "~/ui/SidePanel";
import { Tooltip } from "~/ui/Tooltip";
import { useWork } from "~/ui/use-work";
import { ILanguageServersService, newForm } from "../language-servers-service";
import { Unread } from "./controls/CheckAgain";
import { About, Find, Page, Pending, RepoPicker, Section, useSettingsRepo } from "./controls/layout";
import { ABOVE, AddTile, type Health, HealthLine, TILE, TILE_OPEN, TileGrid } from "./controls/tiles";
import { ServerForm } from "./ServerForm";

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
export const openLanguage = (id: string | null) => setState({ settingsPage: "language-servers", settingsDrawer: id });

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
 * A tile opens the language in a drawer, where its server is chosen and its linters are added. A
 * server that isn't there is installed from a popover on its tile, which shows the command before it runs.
 */
export function LanguageServers() {
  const { review } = useSettingsRepo();
  const [isAdding, setAdding] = useState(false);
  const { q, read } = useLanguageServers(review);
  const languages = [...(q.data?.languages ?? [])].sort((a, b) => nameOf(a).localeCompare(nameOf(b)));
  const here = languages.filter((l) => l.inUse);
  const others = languages.filter((l) => !l.inUse);
  const tile = (language: Language, isHere: boolean) => (
    <LanguageTile key={language.id} language={language} isHere={isHere} read={read} review={review} />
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
              <TileGrid most={2}>{here.map((l) => tile(l, true))}</TileGrid>
            </Section>
          ) : null}
          <Section
            title={here.length ? "Other languages" : "All languages"}
            about={review ? undefined : "Run nit in a repository to turn its language servers on"}
          >
            <TileGrid most={3}>
              {others.map((l) => tile(l, false))}
              <AddTile
                label="Add a server"
                name="Add a server for another language"
                hint="For another language, like Nix"
                onClick={() => setAdding(true)}
              />
            </TileGrid>
          </Section>
        </>
      )}
      <NewServerDrawer open={isAdding} onClose={() => setAdding(false)} />
    </Page>
  );
}

/**
 * A server of yours for a language nit has none for (Nix, Elixir): its command and the files it
 * reads. Saved, it is a language of its own on this page, turned on per repository like the rest.
 */
function NewServerDrawer({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { review } = useSettingsRepo();
  const service = useService(ILanguageServersService);
  const saving = useWork();
  return (
    <SidePanel
      open={open}
      onOpenChange={(isOpen) => !isOpen && onClose()}
      title="Add a server"
      about="For a language nit has none for"
      width="w-[560px]"
    >
      <SidePanelBody className="px-5 pt-1 pb-6">
        {open ? (
          <ServerForm
            language={null}
            initial={{ ...newForm(null), files: [{ ext: "", languageId: "" }] }}
            was={null}
            purpose="server"
            error={saving.error ? reasonOf(saving.error) : null}
            isSaving={saving.isWorking}
            review={review}
            onSave={(s) => saving.start(() => service.save(s, review).then(onClose))}
            onCancel={onClose}
          />
        ) : null}
      </SidePanelBody>
    </SidePanel>
  );
}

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

/** A state in a word or two, for a tile; its tooltip says it in full. */
const SHORT: Record<IntelProvider["state"], string> = {
  "not-installed": "Not installed",
  installing: "Installing",
  disabled: "Off",
  idle: "On",
  starting: "Starting",
  loading: "Loading",
  ready: "Ready",
  restarting: "Restarting",
  off: "Stopped",
};

const HEALTH: Record<IntelProvider["state"], Health> = {
  "not-installed": "warn",
  installing: "busy",
  disabled: "idle",
  idle: "ok",
  starting: "busy",
  loading: "busy",
  ready: "ok",
  restarting: "busy",
  off: "bad",
};

/** How a server is doing: a dot's colour and a word or two. */
export const healthOf = (p: IntelProvider): { health: Health; says: string } =>
  p.installFailed ? { health: "bad", says: "Install failed" } : { health: HEALTH[p.state], says: SHORT[p.state] };

/** A language's logo on a tile of its own. */
export const LanguageMark = ({ id, size }: { id: string; size: "lg" | "sm" }) => (
  <span
    className={`flex shrink-0 items-center justify-center rounded-control bg-inset ${size === "lg" ? "size-10" : "size-8"}`}
  >
    <LanguageIcon id={id} size={size === "lg" ? 20 : 16} />
  </span>
);

/**
 * A server's tile: its mark, its name, how it is doing and what runs, its controls at the right;
 * under them why it isn't running, or its install. On the page for each language, and in a
 * language's drawer for its server and its linters.
 */
export function ServerTile({
  mark,
  title,
  health,
  says,
  state,
  detail,
  controls,
  note,
  children,
}: {
  mark: ReactNode;
  title: ReactNode;
  health: Health;
  says: string;
  /** The state in full, said on hover over the dot. */
  state?: string;
  /** What runs: the program and its version. */
  detail?: string | null;
  controls?: ReactNode;
  /** Why it isn't running, or what is wrong with it. */
  note?: ReactNode;
  children?: ReactNode;
}) {
  // The state keeps its words; what runs is cut first.
  const line = (
    <span className="flex shrink-0">
      <HealthLine health={health}>{says}</HealthLine>
    </span>
  );
  return (
    <div data-row className={`${TILE} px-3 py-2.5`}>
      <div className="flex min-h-10 items-center gap-3">
        {mark}
        <div className="flex min-w-0 flex-1 flex-col">
          {title}
          <div className="mt-0.5 flex min-w-0 items-center gap-1.5">
            {state ? (
              <Tooltip side="top" label={state}>
                <span className={`${ABOVE} flex shrink-0`}>{line}</span>
              </Tooltip>
            ) : (
              line
            )}
            {detail ? (
              <>
                <span aria-hidden className="text-caption text-ink-3">
                  ·
                </span>
                <span className="min-w-0 truncate font-mono text-micro text-ink-3">{detail}</span>
              </>
            ) : null}
          </div>
        </div>
        {controls ? <span className={`${ABOVE} flex shrink-0 items-center gap-1`}>{controls}</span> : null}
      </div>
      {note ? <div className="mt-2 pl-11 text-caption text-pretty">{note}</div> : null}
      {children}
    </div>
  );
}

/** A server's switch and its install, shared by its tile's controls and the line under them. */
export function useServer(server: IntelProvider, read: ReadProviders, review: string | null) {
  const at = useRef<HTMLDivElement>(null);
  const [isOpen, setOpen] = useState(false);
  const { isOn, flip, install } = useServerSwitch(server, read, review);
  const isMissing = server.state === "not-installed";
  const failed = isMissing ? server.installFailed : null;
  // Said until it is on: what turning it on lets run. What makes its answers poor is said always.
  const risk = server.enabled ? null : server.caution;
  return {
    server,
    review,
    at,
    isOpen,
    setOpen,
    isOn,
    flip,
    isMissing,
    failed,
    risk,
    // Its install says these in full, beside the button that runs it.
    caution: isMissing ? "" : [risk, server.warning].filter(Boolean).join(" "),
    // Why it stopped, or why one of yours isn't there. A failed install says it beside its command.
    why: failed ? null : whyNot(server),
    start: () => install({ turnOn: review !== null, saysWhy: () => at.current?.isConnected ?? false }),
  };
}

type Served = ReturnType<typeof useServer>;

/**
 * A server's controls: what to know before turning it on, that it runs for the agent, and its
 * switch; while it isn't there, the button that shows its install.
 */
export function ServerControls({ s }: { s: Served }) {
  const { server } = s;
  return (
    <>
      {s.caution ? <About label={`the ${server.name} server`} doc={s.caution} mark="caution" /> : null}
      {server.forAgent ? (
        <Tooltip side="top" label="Started for the agent's tools in this review. It stays off for the repository.">
          <span role="img" aria-label="Started for the agent" className="flex w-7 justify-center text-ink-3">
            <Sparks width={14} height={14} />
          </span>
        </Tooltip>
      ) : null}
      {s.isMissing || server.state === "installing" ? (
        server.install ? (
          <InstallPopover s={s} install={server.install} />
        ) : null
      ) : (
        <Switch
          on={s.isOn}
          disabled={s.review === null}
          onChange={s.flip}
          label={`${server.name} server for this repository, ${stateOf(server)}${server.caution ? `. ${server.caution}` : ""}`}
        />
      )}
    </>
  );
}

/**
 * A server's install, in a popover from its button: the command to read before it runs, what to know
 * first, and Run it. It stays open while the install runs, and says why one failed beside Try again.
 */
function InstallPopover({ s, install }: { s: Served; install: string }) {
  const { server } = s;
  const isInstalling = server.state === "installing";
  return (
    <Popover.Root open={s.isOpen} onOpenChange={s.setOpen}>
      <Popover.Trigger
        render={
          <IconButton
            label={`Install the ${server.name} server`}
            side="top"
            tone={s.failed ? "bad" : "default"}
            loading={isInstalling}
          >
            <Download width={16} height={16} />
          </IconButton>
        }
      />
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={12} className="z-[60]">
          <Popover.Popup className={`${POPUP} flex w-[min(380px,calc(100vw-24px))] flex-col gap-2.5 p-3`}>
            <Popover.Title className="text-body font-medium text-ink">Install the {server.name} server</Popover.Title>
            <InstallCommand command={install} />
            {s.failed ? (
              <p role="alert" className="text-caption text-pretty text-red-ink">
                {s.failed}
              </p>
            ) : null}
            <Note text={server.warning} />
            <Note text={s.risk} />
            <div className="flex items-center justify-end gap-2 pt-0.5">
              <Popover.Close
                render={
                  <Button size="sm" tone="ghost">
                    Cancel
                  </Button>
                }
              />
              <Button size="sm" tone="primary" loading={isInstalling} onClick={s.start}>
                {s.failed ? "Try again" : "Run it"}
              </Button>
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

/** Under a tile: why its server stopped, or why one of yours isn't there. */
export function ServerUnder({ s }: { s: Served }) {
  return s.why ? (
    <p ref={s.at} className="mt-2 pl-11 text-caption text-pretty text-ink-2">
      {s.why}
    </p>
  ) : (
    <span ref={s.at} hidden />
  );
}

/** One language as a tile: the server that answers for it, how it is doing, and its switch or install. */
function LanguageTile({
  language,
  isHere,
  read,
  review,
}: {
  language: Language;
  isHere: boolean;
  read: ReadProviders;
  review: string | null;
}) {
  const isFound = useIsFound();
  const name = nameOf(language);
  const server = language.answering;
  const program = server?.program ?? PROGRAMS[language.id] ?? null;
  if (!isFound(name, Object.keys(language.files), `${program ?? ""} ${language.chosen ?? ""}`)) return null;
  const linters = language.linters.length;
  const detail = [
    program ?? language.chosen,
    server?.version,
    linters ? `+ ${linters} linter${linters > 1 ? "s" : ""}` : null,
  ]
    .filter(Boolean)
    .join(" ");
  const title = (
    <button
      type="button"
      data-tile-open
      aria-label={`${name} settings`}
      onClick={() => openLanguage(language.id)}
      className={`${TILE_OPEN} truncate text-body font-medium text-ink`}
    >
      {name}
    </button>
  );
  const mark = <LanguageMark id={language.id} size={isHere ? "lg" : "sm"} />;
  const files = isHere ? <Files exts={Object.keys(language.files)} /> : null;
  if (!server)
    return (
      <ServerTile
        mark={mark}
        title={title}
        health={language.problem ? "bad" : "idle"}
        says={language.problem ? "Can't start" : "No server"}
        detail={detail}
        note={language.problem ? <span className="text-red-ink">{language.problem}</span> : null}
      >
        {files}
      </ServerTile>
    );
  return <LanguageServerTile {...{ server, mark, title, detail, files, read, review }} />;
}

function LanguageServerTile({
  server,
  mark,
  title,
  detail,
  files,
  read,
  review,
}: {
  server: IntelProvider;
  mark: ReactNode;
  title: ReactNode;
  detail: string;
  files: ReactNode;
  read: ReadProviders;
  review: string | null;
}) {
  const s = useServer(server, read, review);
  return (
    <ServerTile
      mark={mark}
      title={title}
      {...healthOf(server)}
      state={stateOf(server)}
      detail={detail}
      controls={<ServerControls s={s} />}
    >
      <ServerUnder s={s} />
      {files}
    </ServerTile>
  );
}

/** The files a language's server reads, as chips at the foot of its tile. */
function Files({ exts }: { exts: string[] }) {
  const shown = exts.slice(0, 6);
  return (
    <div className="mt-2.5 flex min-w-0 items-center gap-1 border-t border-line-soft pt-2">
      {shown.map((e) => (
        <span key={e} className="rounded-chip bg-inset px-1.5 font-mono text-micro leading-5 text-ink-2">
          .{e}
        </span>
      ))}
      {exts.length > shown.length ? (
        <span className="px-1 text-caption text-ink-3">+{exts.length - shown.length}</span>
      ) : null}
    </div>
  );
}

/** What installs a server, to read before it runs, with Copy. */
function InstallCommand({ command }: { command: string }) {
  const clipboard = useService(IClipboardService);
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex items-start gap-2 rounded-control bg-inset py-1 pr-1 pl-3 inset-ring inset-ring-line-soft">
      <span aria-hidden className="pt-1 font-mono text-caption text-ink-3 select-none">
        $
      </span>
      <code className="min-w-0 flex-1 pt-1 font-mono text-caption text-ink wrap-anywhere">{command}</code>
      <IconButton
        label={copied ? "Copied" : "Copy the command"}
        size="sm"
        side="top"
        onClick={async () => setCopied(await clipboard.write(command))}
      >
        {copied ? <Check width={14} height={14} /> : <Copy width={14} height={14} />}
      </IconButton>
    </div>
  );
}

/** What to know before turning a server on. */
const Note = ({ text }: { text: string | null | undefined }) =>
  text ? (
    <p className="flex gap-1.5 text-caption text-pretty text-ink-3">
      <WarningTriangle aria-hidden width={14} height={14} className="mt-px shrink-0 text-orange" />
      {text}
    </p>
  ) : null;
