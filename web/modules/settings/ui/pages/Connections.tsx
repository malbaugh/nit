import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { api } from "~/shared/server/api";
import { githubAccountQuery, queryClient } from "~/shared/server/query";
import { appScheme, bookmarklet } from "~/shared/services/host-links";
import { SETTINGS } from "../../settings-defs";
import { Status } from "../controls/CheckAgain";
import { Card, Cmd, Page, Pending, Row, Section, useSettingsRepo } from "../controls/layout";
import { SecretField } from "../controls/SecretField";
import { Setting } from "../controls/Setting";

function GitHub() {
  const { review } = useSettingsRepo();
  const q = useQuery(githubAccountQuery(review));
  // No answer means no GitHub remote: the server only fails this when there's no repo to ask about.
  const a = q.isError ? null : q.data;
  if (a === undefined)
    return (
      <Section title="GitHub">
        <Pending labels={["Account", "Token"]} />
      </Section>
    );
  if (a === null)
    return (
      <Section title="GitHub">
        <Card>
          <Row label="Account" find="sign in login token">
            <Status tone="bg-ink-3" text="This repository has no GitHub remote" />
          </Row>
        </Card>
      </Section>
    );
  const via = a.source === "nit" ? "token" : "GitHub CLI";
  const status = a.login
    ? { tone: "bg-green", text: `${a.login} · ${via}` }
    : a.source
      ? { tone: "bg-red", text: `The ${via} login was refused` }
      : { tone: "bg-orange", text: "Not signed in" };
  return (
    <Section title="GitHub">
      <Card>
        <Row
          label="Account"
          find="sign in login"
          hint={
            a.login ? undefined : (
              <>
                Run <Cmd>gh auth login</Cmd>, or add a token
              </>
            )
          }
        >
          <Status {...status} onCheck={() => void q.refetch()} />
        </Row>
        <Row
          label="Token"
          doc="Optional, used instead of the GitHub CLI's login."
          more="Fine-grained: Pull requests read and write, Checks and Commit statuses read. Classic: repo."
          find="pat secret key scopes permissions fine-grained classic repo"
          wide
        >
          <SecretField
            label="GitHub token"
            placeholder="github_pat_…"
            saved={a.saved}
            store={async (token) => {
              const next = await api.saveGitHubToken(token, review);
              queryClient.setQueryData(githubAccountQuery(review).queryKey, next);
              return next.saved;
            }}
          />
        </Row>
        <OpenFromGitHub />
        <Setting def={SETTINGS.pollSeconds} />
        <Setting def={SETTINGS.syncViewed} />
      </Card>
    </Section>
  );
}

/**
 * A bookmark that opens the GitHub page you're on in nit, through what opens nit's links
 * (`nit://github.com/…`): nit's Mac app, or its desktop entry on Linux. Where neither is, there
 * is no row.
 */
function OpenFromGitHub() {
  const scheme = appScheme();
  const link = useRef<HTMLAnchorElement>(null);
  // React refuses to write a `javascript:` address: it is set on the element.
  useEffect(() => {
    if (scheme) link.current?.setAttribute("href", bookmarklet(scheme));
  }, [scheme]);
  if (!scheme) return null;
  return (
    <Row
      label="Open from GitHub"
      doc="Drag to your bookmarks bar. On a repository, a file, a commit or a pull request, it opens that in nit."
      find="bookmark bookmarklet deep link nit:// open pull request repository file browser"
    >
      {/* biome-ignore lint/a11y/useValidAnchor: its javascript: address is set above, where React lets it be; clicked here, it says to open a repository first */}
      <a
        ref={link}
        title="Drag to your bookmarks bar"
        className="inline-flex h-7 shrink-0 cursor-grab items-center rounded-control bg-surface px-2.5 text-body font-medium whitespace-nowrap text-ink shadow-raised hover:wash-hover"
      >
        Open in nit
      </a>
    </Row>
  );
}

export function Connections() {
  return (
    <Page title="Connections" about="The account nit reads pull requests with.">
      <GitHub />
    </Page>
  );
}
