import { useQuery } from "@tanstack/react-query";
import { use } from "react";
import { Dot, MOVING, stateOf, whyNot } from "~/modules/symbols/ui/IntelStatus";
import { InstallMenu, type ReadProviders, useServerSwitch } from "~/modules/symbols/ui/server-controls";
import type { IntelProvider } from "~/shared/server/api";
import { languagesQuery } from "~/shared/server/query";
import { Switch } from "~/ui/Field";
import { WarningTriangle } from "~/ui/icons";
import { Tooltip } from "~/ui/Tooltip";
import { Status } from "./controls/CheckAgain";
import { Card, Find, Page, Pending, RepoPicker, Row, Section, useSettingsRepo } from "./controls/layout";

/** The languages nit reads that no language server is run for, by the names the server gives its grammars. */
const ALONE: Record<string, { name: string; files: string[] }> = {
  css: { name: "CSS", files: ["css"] },
  shell: { name: "Shell", files: ["sh", "bash", "zsh"] },
  sql: { name: "SQL", files: ["sql"] },
};
/** Servers that answer for more than the language they are named after. */
const NAMES: Record<string, string> = { typescript: "TypeScript, JavaScript", cpp: "C, C++" };

/** The states worth a word beside the dot; off and waiting are said by the switch. */
const SAY = new Set<IntelProvider["state"]>([
  "not-installed",
  "installing",
  "starting",
  "loading",
  "ready",
  "restarting",
  "off",
]);

type Language = { id: string; name: string; files: string[]; server: IntelProvider | null };

/**
 * Every language nit reads, one a line, with its language server where it has one: a switch, or
 * the menu that installs it. This repository's languages come first.
 */
export function Languages() {
  const { review } = useSettingsRepo();
  const q = useQuery({
    ...languagesQuery(review),
    // Asked again while a server is on its way up.
    refetchInterval: (x) => (x.state.data?.providers.some((p) => MOVING.has(p.state)) ? 1500 : false),
  });
  const { refetch } = q;
  const read = async () => (await refetch()).data?.providers;
  const providers = q.data?.providers ?? [];
  const languages: Language[] = [
    ...providers
      .filter((p) => p.source === "lsp")
      .map((p) => ({ id: p.id, name: NAMES[p.id] ?? p.name, files: p.languages, server: p })),
    ...(providers.find((p) => p.source === "tree-sitter")?.languages ?? [])
      .filter((l) => l in ALONE)
      .map((l) => ({ id: l, ...ALONE[l], server: null })),
  ].sort((a, b) => a.name.localeCompare(b.name));
  const isHere = (l: Language) => l.server !== null && l.server.inUse !== false;
  const line = (l: Language) => <LanguageLine key={l.id} language={l} read={read} review={review} />;
  const here = languages.filter(isHere);
  const others = languages.filter((l) => !isHere(l));
  return (
    <Page
      title="Languages"
      about="nit reads all of these with nothing to install. A language server adds types on hover, implementations and callers."
      action={<RepoPicker />}
    >
      {q.isError ? (
        <Section>
          <Card>
            <Row label="Languages" find="lsp language server">
              <Status tone="bg-red" text="Couldn't be read" onCheck={() => void q.refetch()} />
            </Row>
          </Card>
        </Section>
      ) : !q.data ? (
        <Section>
          <Pending labels={["TypeScript, JavaScript", "Rust", "Python"]} />
        </Section>
      ) : (
        <>
          {here.length ? (
            <Section title="In this repository">
              <Lines>{here.map(line)}</Lines>
            </Section>
          ) : null}
          <Section
            title={here.length ? "Other languages" : "All languages"}
            about={review ? undefined : "Run nit in a repository to turn its language servers on"}
          >
            <Lines>{others.map(line)}</Lines>
          </Section>
        </>
      )}
    </Page>
  );
}

/** The two groups share their columns, so names, files and servers line up down the page. */
const Lines = ({ children }: { children: React.ReactNode }) => (
  <Card>
    <div className="-mx-4 py-1">{children}</div>
  </Card>
);

function LanguageLine({
  language: { name, files, server },
  read,
  review,
}: {
  language: Language;
  read: ReadProviders;
  review: string | null;
}) {
  const query = use(Find);
  const endings = files.map((f) => `.${f}`).join(" ");
  const about = `languages lsp server definition references hover tree-sitter syntax ${name} ${server?.program ?? ""} ${endings}`;
  if (query && !about.toLowerCase().includes(query)) return null;
  const caution = [server?.warning, server?.caution].filter(Boolean).join(" ");
  return (
    <div data-row className="group/line px-4 hover:bg-hover">
      <div className="grid h-8 grid-cols-[10rem_minmax(0,1fr)_minmax(0,16rem)] items-center gap-3 @max-[720px]/settings:grid-cols-[10rem_minmax(0,1fr)]">
        <span className="truncate text-body font-medium text-ink">{name}</span>
        <span title={endings} className="truncate font-mono text-caption text-ink-3 @max-[720px]/settings:hidden">
          {endings}
        </span>
        <span className="flex min-w-0 items-center justify-end gap-2.5">
          {/* A server that evaluates the branch's own build files says so before it's on; one
              whose answers the checkout spoils says why. */}
          {caution ? (
            <Tooltip side="top" label={caution}>
              <span role="img" aria-label={caution} className="flex shrink-0 text-ink-3 hover:text-orange">
                <WarningTriangle width={14} height={14} />
              </span>
            </Tooltip>
          ) : null}
          {server ? (
            <>
              <ServerSaid server={server} />
              <ServerControl server={server} read={read} review={review} />
            </>
          ) : (
            <span className="sr-only">Read by nit alone</span>
          )}
        </span>
      </div>
    </div>
  );
}

/** The server's state when it is worth a word, why it isn't on, and its program and version. */
function ServerSaid({ server }: { server: IntelProvider }) {
  return (
    <span className="flex min-w-0 items-center gap-2 text-caption text-ink-2">
      <ServerState server={server} />
      {server.forAgent ? (
        <Tooltip side="top" label="Started for the agent's tools in this review. It stays off for the repository.">
          <span className="text-ink-3">for the agent</span>
        </Tooltip>
      ) : null}
      <span className="truncate font-mono text-ink-3">
        {[server.program, server.version].filter(Boolean).join(" ")}
      </span>
    </span>
  );
}

function ServerState({ server }: { server: IntelProvider }) {
  const why = whyNot(server);
  const state = stateOf(server);
  if (why)
    return (
      <Tooltip side="top" label={why}>
        <span className="flex items-center gap-2">
          <Dot of={server} />
          {state}
          <span className="sr-only">: {why}</span>
        </span>
      </Tooltip>
    );
  return (
    <>
      {server.state === "disabled" ? null : <Dot of={server} />}
      {SAY.has(server.state) ? state : <span className="sr-only">{state}</span>}
    </>
  );
}

/** Turns a server on or off, or offers its install; nothing while it installs, which its state says. */
function ServerControl({
  server,
  read,
  review,
}: {
  server: IntelProvider;
  read: ReadProviders;
  review: string | null;
}) {
  const { isOn, flip, install } = useServerSwitch(server, read, review);
  if (server.state === "installing") return null;
  if (server.state === "not-installed")
    return <InstallMenu server={server} onInstall={install} className="-mr-1 size-6" />;
  return (
    <Switch
      on={isOn}
      disabled={review === null}
      onChange={flip}
      label={`${server.name} server for this repository${server.caution ? `. ${server.caution}` : ""}`}
    />
  );
}
