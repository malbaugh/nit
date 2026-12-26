import { useQuery } from "@tanstack/react-query";
import { agentsQuery, aiRunsQuery, claudeAuthQuery, codexAuthQuery } from "~/shared/server/query";
import { IPreferencesService } from "~/shared/services/preferences-service";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import type { Auth } from "../../../engine";
import { SETTINGS } from "../../../settings-defs";
import { Segmented } from "../../controls/fields";
import { Card, Page, Row, Section } from "../../controls/layout";
import { Setting } from "../../controls/Setting";
import { ApiKey } from "./ApiKey";
import { Learned } from "./Learned";
import { Subscription, WAYS } from "./Subscription";

export function Ai() {
  const p = useStore((s) => s.prefs);
  const preferences = useService(IPreferencesService);
  const claudeQ = useQuery(claudeAuthQuery);
  const codexQ = useQuery(codexAuthQuery);
  const agentsQ = useQuery(agentsQuery);
  const claude: Auth = claudeQ.data ?? null;
  const codex: Auth = codexQ.data ?? null;
  const found = agentsQ.data ?? [];
  const runsQ = useQuery(aiRunsQuery);
  const check = () => {
    void claudeQ.refetch();
    void codexQ.refetch();
    void agentsQ.refetch();
    void runsQ.refetch();
  };
  const chosen = runsQ.data?.chosen;
  const provider = chosen?.key ?? null;
  // Back to a subscription: Claude Code, unless Codex is the one signed in.
  const codexOnly = !!codex?.loggedIn && !claude?.loggedIn;
  const pick = (way: "subscription" | "key") =>
    preferences.updatePreferences(
      way === "key"
        ? { reviewer: "nit" }
        : codexOnly
          ? { reviewer: "codex", codexAuth: "login" }
          : { reviewer: "claude", auth: "login" },
    );
  return (
    <Page title="AI" about="What runs AI with you: your subscription, or an API key.">
      <Section>
        <Card>
          <Row
            label={SETTINGS.reviewer.label}
            doc={SETTINGS.reviewer.doc}
            find={SETTINGS.reviewer.find}
            configKey={SETTINGS.reviewer.configKey}
            changed={p.reviewer !== "auto"}
            onReset={() => preferences.updatePreferences({ reviewer: "auto" })}
          >
            <Segmented
              label={SETTINGS.reviewer.label}
              value={provider ? "key" : "subscription"}
              options={WAYS}
              onChange={pick}
            />
          </Row>
          {provider ? (
            <ApiKey provider={provider} runs={chosen?.runs} claude={claude} codex={codex} />
          ) : (
            <Subscription
              found={found}
              runs={chosen?.runs}
              claude={claude}
              codex={codex}
              listed={!!agentsQ.data}
              onCheck={check}
            />
          )}
        </Card>
      </Section>
      <Section>
        <Card>
          <Setting def={SETTINGS.nits} />
          <Setting def={SETTINGS.guided} />
          <Row
            label="Project guidelines"
            doc="The reviewer follows the project's own rules."
            more="Read from the base branch, so a pull request can't rewrite them: AGENTS.md, CLAUDE.md, REVIEW.md, BUGBOT.md, .claude/rules and Copilot's instructions."
            find="agents.md claude.md review.md bugbot rules copilot cursor instructions"
          >
            {null}
          </Row>
        </Card>
      </Section>
      <Learned />
    </Page>
  );
}
