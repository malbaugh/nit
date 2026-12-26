import { useState } from "react";
import { openDocs } from "~/modules/docs/toc";
import { api } from "~/shared/server/api";
import { IClipboardService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import { Button } from "~/ui/Button";
import { Switch } from "~/ui/Field";
import { Copy } from "~/ui/icons";
import { Select } from "~/ui/Select";
import { Tooltip } from "~/ui/Tooltip";
import { Card, Page, Row, Section } from "../controls/layout";
import { refreshConfig, useEntry } from "../controls/Setting";
import { TrialLink } from "../LicenseSettings";
import { useSwitchNotSaved } from "./ai/Learned";

/**
 * How each agent is told about nit's server (the command to run once), and how it gets the skills
 * that teach it when to reach for the tools: installed where `nit mcp skill` knows the agent's
 * folder, printed for its own instructions where it doesn't.
 */
const MCP_AGENTS: { value: string; label: string; add: string; skill: string; byHand?: boolean }[] = [
  { value: "claude", label: "Claude Code", add: "claude mcp add nit -- nit mcp", skill: "nit mcp skill" },
  { value: "codex", label: "Codex", add: "codex mcp add nit -- nit mcp", skill: "nit mcp skill" },
  {
    value: "claude-desktop",
    label: "Claude Desktop",
    add: "nit mcp add claude-desktop",
    skill: "nit mcp skill --print",
  },
  { value: "opencode", label: "opencode", add: "nit mcp add opencode", skill: "nit mcp skill" },
  { value: "cursor", label: "Cursor", add: "nit mcp", skill: "nit mcp skill", byHand: true },
  { value: "gemini", label: "Gemini CLI", add: "nit mcp", skill: "nit mcp skill", byHand: true },
  { value: "other", label: "Another agent", add: "nit mcp", skill: "nit mcp skill --print", byHand: true },
];

/** What the tools answer, for a reader who wants all of it. */

/** A command in a field: a click copies it. */
function CopyCommand({ command }: { command: string }) {
  const clipboard = useService(IClipboardService);
  return (
    <Tooltip side="top" label="Copy the command">
      <button
        type="button"
        onClick={() => clipboard.copy(command, "the command")}
        className="group/copy flex h-7 w-full min-w-0 items-center gap-2 rounded-control bg-field px-2 text-left inset-ring inset-ring-line hover:bg-hover active:scale-97"
      >
        <span className="min-w-0 flex-1 truncate font-mono text-caption text-ink">{command}</span>
        <Copy width={14} height={14} className="shrink-0 text-ink-3 group-hover/copy:text-ink" />
      </button>
    </Tooltip>
  );
}

/** A setting of what the agent's tools may do on their own: on unless set off. */
function AgentSwitch({
  configKey,
  label,
  doc,
  more,
  find,
}: {
  configKey: string;
  label: string;
  doc: string;
  more?: string;
  find: string;
}) {
  const entry = useEntry(configKey);
  const [flipped, setFlipped] = useState<boolean>();
  const notSaved = useSwitchNotSaved();
  if (!entry) return null;
  const set = async (on: boolean) => {
    setFlipped(on);
    try {
      await api.setConfig(configKey, on);
    } catch (e) {
      notSaved(label, on, e, () => void set(on));
    }
    refreshConfig();
    setFlipped(undefined);
  };
  return (
    <Row label={label} doc={doc} more={more} configKey={configKey} find={find}>
      <Switch on={flipped ?? entry.value !== false} onChange={(on) => void set(on)} label={label} />
    </Row>
  );
}

/** `nit mcp`: nit's code tools for an agent of your own. Pick the agent; it shows the two commands to run. */
export function Mcp() {
  const [agent, setAgent] = useState(MCP_AGENTS[0].value);
  const picked = MCP_AGENTS.find((a) => a.value === agent) ?? MCP_AGENTS[0];
  const find = MCP_AGENTS.map((a) => `${a.label} ${a.add}`).join(" ");
  return (
    <Page
      title="MCP"
      about="nit's code tools for your own coding agent. They only read. Part of nit Pro."
      action={<TrialLink />}
    >
      <Section>
        <Card>
          <Row label="Your agent" find={`mcp server tools add install ${find}`}>
            <Select label="Your agent" value={agent} options={MCP_AGENTS} onChange={setAgent} />
          </Row>
          <Row
            label="Add nit"
            doc={picked.byHand ? "Give your agent this command as an MCP server." : "Run it once."}
            find="mcp server tools add install"
            wide
          >
            <CopyCommand command={picked.add} />
          </Row>
          <Row
            label="Add the skills"
            doc={
              picked.skill.endsWith("--print")
                ? "Prints them, to add to the agent's instructions."
                : "They teach the agent when to use the tools."
            }
            find="mcp skill install instructions"
            wide
          >
            <CopyCommand command={picked.skill} />
          </Row>
        </Card>
      </Section>
      <Section title="The agent may">
        <Card>
          <AgentSwitch
            configKey="ai.start-language-servers"
            label="Start a language server"
            doc="So callers, types and the blast radius are exact."
            more="When the agent asks about a file, nit starts the language server installed for it, for that review. Never one that runs the branch's build files (Rust, Ruby, C#, Zig) or one you added in config.toml: turn those on in Languages."
            find="lsp language server exact callers types typescript go python automatic"
          />
          <AgentSwitch
            configKey="ai.fetch-sources"
            label="Fetch a dependency's source"
            doc="For a package this checkout hasn't installed."
            more="nit clones the package's repository at that version, once, into its own folder. Off, only installed packages are read."
            find="package library source clone node_modules dependency"
          />
          <Row
            label="What the tools answer"
            find="mcp tool review blast_radius checks diff definition references callers search source read"
          >
            <Button tone="ghost" className="-mr-1.5" onClick={() => openDocs("mcp")}>
              Read the docs
            </Button>
          </Row>
        </Card>
      </Section>
    </Page>
  );
}
