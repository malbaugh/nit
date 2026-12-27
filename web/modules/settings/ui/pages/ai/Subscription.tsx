import type { ReactNode } from "react";
import type { KnownAgent } from "~/shared/server/nit";
import type { AiWay } from "~/shared/server/wire";
import { IPreferencesService } from "~/shared/services/preferences-service";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Select } from "~/ui/Select";
import { type Auth, authStatus } from "../../../engine";
import { SETTINGS } from "../../../settings-defs";
import { Status } from "../../controls/CheckAgain";
import { Cmd, Row } from "../../controls/layout";
import { Setting } from "../../controls/Setting";
import { AgentChoices, ModelRow } from "./Model";

/** The reviewer's value for an agent started by a command you give, not one nit knows by name. */
const CUSTOM = "custom";

type Found = {
  found: KnownAgent[];
  /** The agents were asked for: one not among them isn't on this machine. */
  listed: boolean;
};

/** Another agent has other models: what was chosen for the last one doesn't carry over. */
function useOtherAgent() {
  const preferences = useService(IPreferencesService);
  return (id: string) =>
    preferences.updatePreferences({ reviewer: "acp", acpAgent: id === CUSTOM ? "" : id, acpModel: "", acpEffort: "" });
}

/** A subscription: the agent you are signed in to, its sign-in, and its model. */
export function Subscription({
  found,
  runs,
  claude,
  codex,
  listed,
  onCheck,
}: Found & {
  /** What Settings picked, or what it takes when nothing is picked. */
  runs: AiWay | undefined;
  claude: Auth;
  codex: Auth;
  onCheck: () => void;
}) {
  const preferences = useService(IPreferencesService);
  const which = runs === "acp" ? "other" : runs === "codex" ? "codex" : "claude";
  const other = useOtherAgent();
  const pick = (v: string) => {
    if (v === "claude") return preferences.updatePreferences({ reviewer: "claude", auth: "login" });
    if (v === "codex") return preferences.updatePreferences({ reviewer: "codex", codexAuth: "login" });
    return other(found[0]?.id ?? CUSTOM);
  };
  return (
    <>
      <Row
        label="Agent"
        find={`claude codex acp agent gemini antigravity opencode ${found.map((a) => a.name).join(" ")}`}
      >
        <Select
          label="Agent"
          value={which}
          options={[
            { value: "claude", label: "Claude Code" },
            { value: "codex", label: "Codex" },
            { value: "other", label: "Other agent" },
          ]}
          onChange={pick}
        />
      </Row>
      {which === "claude" ? (
        <ClaudeCode auth={claude} onCheck={onCheck} />
      ) : which === "codex" ? (
        <Codex auth={codex} onCheck={onCheck} />
      ) : (
        <OtherAgent found={found} listed={listed} />
      )}
    </>
  );
}

function ClaudeCode({ auth: claude, onCheck }: { auth: Auth; onCheck: () => void }) {
  return (
    <>
      <Account
        name="Claude Code"
        auth={claude}
        install="Install Claude Code, then sign in"
        signIn={
          <>
            Run <Cmd>claude</Cmd>, then <Cmd>/login</Cmd>
          </>
        }
        onCheck={onCheck}
      />
      <ModelRow source="claude" def={SETTINGS.model} ready={!!claude?.installed} asked={claude?.method ?? ""} />
      <Setting def={SETTINGS.effort} />
    </>
  );
}

function Codex({ auth: codex, onCheck }: { auth: Auth; onCheck: () => void }) {
  return (
    <>
      <Account
        name="Codex"
        auth={codex}
        install={
          <>
            Install it: <Cmd>npm i -g @openai/codex</Cmd>
          </>
        }
        signIn={
          <>
            Run <Cmd>codex login</Cmd>
          </>
        }
        onCheck={onCheck}
      />
      <ModelRow source="codex" def={SETTINGS.codexModel} ready={!!codex?.installed} asked={codex?.method ?? ""} />
      <Setting def={SETTINGS.codexEffort} />
    </>
  );
}

/** Whether you are signed in to an agent, and what to do when you aren't. */
function Account({
  name,
  auth,
  install,
  signIn,
  onCheck,
}: {
  name: string;
  auth: Auth;
  /** What to do when it isn't on this machine, and when it is but you aren't signed in. */
  install: ReactNode;
  signIn: ReactNode;
  onCheck: () => void;
}) {
  const hint = !auth ? undefined : !auth.installed ? install : !auth.loggedIn ? signIn : undefined;
  return (
    <Row label="Account" find="sign in login status" hint={hint}>
      <Status {...authStatus(name, auth, false)} onCheck={onCheck} />
    </Row>
  );
}

/** One of the agents nit knows by name, or one started by a command you give. */
function OtherAgent({ found, listed }: Found) {
  const p = useStore((s) => s.prefs);
  const other = useOtherAgent();
  const agent = found.find((a) => a.id === p.acpAgent);
  return (
    <>
      <Row
        label="Which"
        doc="On its own sign-in. Applying comments still uses Claude Code."
        find="acp agent client protocol path installed"
        hint={
          p.acpAgent && listed && !agent ? (
            <>
              Install it, or pick another: nit looks for it on your <Cmd>PATH</Cmd>
            </>
          ) : undefined
        }
      >
        <Select
          label="Which agent"
          value={p.acpAgent || CUSTOM}
          options={[
            ...found.map((a) => ({ value: a.id, label: a.name })),
            // One named in config.toml that isn't on this machine is still what is chosen.
            ...(p.acpAgent && !agent ? [{ value: p.acpAgent, label: p.acpAgent }] : []),
            { value: CUSTOM, label: "By its command" },
          ]}
          onChange={other}
        />
      </Row>
      {p.acpAgent ? null : <Setting def={SETTINGS.acpCommand} />}
      {(p.acpAgent ? agent : p.acpCommand.trim()) ? (
        <AgentChoices agent={p.acpAgent} command={p.acpCommand.trim()} />
      ) : null}
    </>
  );
}

export const WAYS: { value: "subscription" | "key"; label: string }[] = [
  { value: "subscription", label: "Subscription" },
  { value: "key", label: "API key" },
];
