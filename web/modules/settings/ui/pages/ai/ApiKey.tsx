import { useQuery } from "@tanstack/react-query";
import { api } from "~/shared/server/api";
import { claudeAuthQuery, codexAuthQuery, compatibleKeyQuery, queryClient } from "~/shared/server/query";
import { IPreferencesService } from "~/shared/services/preferences-service";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Select } from "~/ui/Select";
import { type Auth, keyOwner, PROVIDERS, type Provider, runsWith } from "../../../engine";
import { SETTINGS } from "../../../settings-defs";
import { Row } from "../../controls/layout";
import { SecretField } from "../../controls/SecretField";
import { Setting } from "../../controls/Setting";
import { ModelRow } from "./Model";

/** An API key: whose it is, the key, and the model. */
export function ApiKey({ provider, claude, codex }: { provider: Provider; claude: Auth; codex: Auth }) {
  const p = useStore((s) => s.prefs);
  const preferences = useService(IPreferencesService);
  const serverKey = useQuery(compatibleKeyQuery).data?.hasKey;
  const runs = runsWith(p, claude, codex);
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
          onChange={(v: string) => preferences.updatePreferences({ reviewer: "nit", nitProvider: v as Provider })}
        />
      </Row>
      {provider === "anthropic" ? (
        <Row label="API key" find="anthropic secret claude" wide>
          <SecretField
            label="Anthropic API key"
            placeholder="sk-ant-…"
            saved={!!claude?.hasKey}
            elsewhere={(key) =>
              keyOwner(key) === "openai"
                ? {
                    says: "That's an OpenAI key.",
                    action: "Save it for OpenAI",
                    move: async (k) => {
                      const { hasKey } = await api.saveCodexKey(k);
                      queryClient.setQueryData(codexAuthQuery.queryKey, (a) => (a ? { ...a, hasKey } : a));
                      preferences.updatePreferences({ reviewer: "nit", nitProvider: "openai" });
                    },
                  }
                : null
            }
            store={async (key) => {
              const { hasKey } = await api.saveClaudeKey(key);
              queryClient.setQueryData(claudeAuthQuery.queryKey, (a) => (a ? { ...a, hasKey } : a));
              return hasKey;
            }}
          />
        </Row>
      ) : provider === "openai" ? (
        <Row label="API key" find="openai secret gpt" wide>
          <SecretField
            label="OpenAI API key"
            placeholder="sk-…"
            saved={!!codex?.hasKey}
            elsewhere={(key) =>
              keyOwner(key) === "anthropic"
                ? {
                    says: "That's an Anthropic key.",
                    action: "Save it for Anthropic",
                    move: async (k) => {
                      const { hasKey } = await api.saveClaudeKey(k);
                      queryClient.setQueryData(claudeAuthQuery.queryKey, (a) => (a ? { ...a, hasKey } : a));
                      preferences.updatePreferences({ reviewer: "nit", nitProvider: "anthropic" });
                    },
                  }
                : null
            }
            store={async (key) => {
              const { hasKey } = await api.saveCodexKey(key);
              queryClient.setQueryData(codexAuthQuery.queryKey, (a) => (a ? { ...a, hasKey } : a));
              return hasKey;
            }}
          />
        </Row>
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
