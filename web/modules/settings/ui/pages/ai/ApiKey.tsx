import { useQuery } from "@tanstack/react-query";
import { api } from "~/shared/server/api";
import { aiRunsQuery, claudeAuthQuery, codexAuthQuery, compatibleKeyQuery, queryClient } from "~/shared/server/query";
import type { AiWay, KeyProvider } from "~/shared/server/wire";
import { IPreferencesService } from "~/shared/services/preferences-service";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Select } from "~/ui/Select";
import { type Auth, keyOwner, PROVIDERS } from "../../../engine";
import { SETTINGS } from "../../../settings-defs";
import { Row } from "../../controls/layout";
import { SecretField } from "../../controls/SecretField";
import { Setting } from "../../controls/Setting";
import { ModelRow } from "./Model";

type OwnKey = Exclude<KeyProvider, "compatible">;

/** A saved or removed key can change what runs AI: the server decides again. */
const rethink = () => void queryClient.invalidateQueries({ queryKey: aiRunsQuery.queryKey });

/** A provider's own key: how the row names it, and saving it, which also tells the page it's there. */
const KEYS: Record<
  OwnKey,
  { name: string; label: string; placeholder: string; find: string; save(key: string | null): Promise<boolean> }
> = {
  anthropic: {
    name: "Anthropic",
    label: "Anthropic API key",
    placeholder: "sk-ant-…",
    find: "anthropic secret claude",
    save: async (key) => {
      const { hasKey } = await api.saveClaudeKey(key);
      queryClient.setQueryData(claudeAuthQuery.queryKey, (a) => (a ? { ...a, hasKey } : a));
      rethink();
      return hasKey;
    },
  },
  openai: {
    name: "OpenAI",
    label: "OpenAI API key",
    placeholder: "sk-…",
    find: "openai secret gpt",
    save: async (key) => {
      const { hasKey } = await api.saveCodexKey(key);
      queryClient.setQueryData(codexAuthQuery.queryKey, (a) => (a ? { ...a, hasKey } : a));
      rethink();
      return hasKey;
    },
  },
};

/** The key of one provider; one pasted for the other offers to be saved there instead. */
function KeyRow({ provider, saved }: { provider: OwnKey; saved: boolean }) {
  const preferences = useService(IPreferencesService);
  const key = KEYS[provider];
  const other: OwnKey = provider === "anthropic" ? "openai" : "anthropic";
  return (
    <Row label="API key" find={key.find} wide>
      <SecretField
        label={key.label}
        placeholder={key.placeholder}
        saved={saved}
        elsewhere={(pasted) =>
          keyOwner(pasted) === other
            ? {
                says: `That's an ${KEYS[other].name} key.`,
                action: `Save it for ${KEYS[other].name}`,
                move: async (k) => {
                  await KEYS[other].save(k);
                  preferences.updatePreferences({ reviewer: "nit", nitProvider: other });
                },
              }
            : null
        }
        store={key.save}
      />
    </Row>
  );
}

/** An API key: whose it is, the key, and the model. */
export function ApiKey({
  provider,
  runs,
  claude,
  codex,
}: {
  provider: KeyProvider;
  /** What the key runs: nit's own engine, or an agent set to run on it. */
  runs: AiWay | undefined;
  claude: Auth;
  codex: Auth;
}) {
  const p = useStore((s) => s.prefs);
  const preferences = useService(IPreferencesService);
  const serverKey = useQuery(compatibleKeyQuery).data?.hasKey;
  return (
    <>
      <Row
        label="Provider"
        find="anthropic openai openrouter ollama lm studio compatible api"
        configKey="ai.nit.provider"
      >
        <Select
          label="Provider"
          value={provider}
          options={PROVIDERS}
          onChange={(v: string) => preferences.updatePreferences({ reviewer: "nit", nitProvider: v as KeyProvider })}
        />
      </Row>
      {provider === "anthropic" || provider === "openai" ? (
        <KeyRow provider={provider} saved={!!(provider === "anthropic" ? claude : codex)?.hasKey} />
      ) : (
        <>
          <Setting def={SETTINGS.nitUrl} />
          <Row label="API key" doc="Only if the server wants one." find="openrouter secret compatible" wide>
            <SecretField
              label="The server's API key"
              placeholder="Its API key"
              saved={!!serverKey}
              store={async (key) => {
                const r = await api.saveCompatibleKey(key);
                queryClient.setQueryData(compatibleKeyQuery.queryKey, r);
                rethink();
                return r.hasKey;
              }}
            />
          </Row>
        </>
      )}
      {/* Each asked of the provider this key is for; a key an agent runs on has that agent's own setting. */}
      <ModelRow
        source={provider}
        def={runs === "claude" ? SETTINGS.model : runs === "codex" ? SETTINGS.codexModel : SETTINGS.nitModel}
        ready={
          runs === "nit" &&
          (provider === "anthropic" ? !!claude?.hasKey : provider === "openai" ? !!codex?.hasKey : !!p.nitUrl.trim())
        }
        asked={provider === "compatible" ? `${p.nitUrl.trim()}:${serverKey}` : "key"}
      />
      <Setting
        def={runs === "claude" ? SETTINGS.effort : runs === "codex" ? SETTINGS.codexEffort : SETTINGS.nitEffort}
      />
    </>
  );
}
