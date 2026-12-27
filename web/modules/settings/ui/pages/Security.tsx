import { useQuery } from "@tanstack/react-query";
import { ISecurityService } from "~/modules/security/security-service";
import type { ScannerSetting } from "~/shared/server/nit";
import { queryClient, securityScannersQuery } from "~/shared/server/query";
import { useService } from "~/shared/state/service";
import { getState } from "~/shared/state/state";
import { buttonLook } from "~/ui/Button";
import { OpenNewWindow } from "~/ui/icons";
import { SETTINGS } from "../../settings-defs";
import { CheckAgain, Unread } from "../controls/CheckAgain";
import { Card, Page, Pending, Row, Section, useSettingsRepo } from "../controls/layout";
import { ConfigSwitch, Setting } from "../controls/Setting";
import { CopyCommand } from "./Mcp";

/** On unless set off: every scanner is, once installed. */
const isNotOff = (value: unknown) => value !== false;

/**
 * The security scanners nit runs on each review: those it knows, found on your PATH, your plugins'
 * own, and GitHub's alerts on a pull request. Each is turned on and off here; one that isn't
 * installed shows the command that installs it.
 */
export function Security() {
  const { review } = useSettingsRepo();
  const q = useQuery(securityScannersQuery(review));
  const security = useService(ISecurityService);
  const listed = q.data?.scanners ?? [];
  const local = listed.filter((s) => s.source !== "github");
  const github = listed.find((s) => s.source === "github");
  // Settings changed what a scan runs: the review's scan, if there is one, starts again with it.
  const changed = () => {
    void queryClient.invalidateQueries({ queryKey: securityScannersQuery(review).queryKey });
    if (getState().security) void security.load();
  };
  return (
    <Page
      title="Security"
      about="Each review is scanned for vulnerable dependencies, secrets and risky code, with the scanners you have."
    >
      {q.isError ? (
        <Section>
          <Unread label="Scanners" find="security scanner trivy semgrep" onCheck={() => void q.refetch()} />
        </Section>
      ) : !q.data ? (
        <Section>
          <Pending labels={["Trivy", "Semgrep", "OSV-Scanner"]} />
        </Section>
      ) : (
        <>
          <Section
            title="Scanners"
            about="Found on your PATH; your repository's own config for each applies"
            action={<CheckAgain onCheck={() => q.refetch()} />}
          >
            <Card>
              {local.map((s) => (
                <ScannerRow key={s.id} scanner={s} after={changed} />
              ))}
            </Card>
          </Section>
          <Section title="Findings">
            <Card>
              <Setting def={SETTINGS.securitySeverity} />
              {github?.key ? (
                <ConfigSwitch
                  on={isNotOff}
                  configKey={github.key}
                  label="GitHub alerts"
                  doc="Dependabot and code scanning alerts for the changed files, on a review with a pull request."
                  more="nit reads them with your GitHub sign-in. Code scanning needs its security_events scope: gh auth refresh -s security_events."
                  find="github dependabot code scanning alerts security"
                  after={changed}
                />
              ) : null}
            </Card>
          </Section>
        </>
      )}
    </Page>
  );
}

/** A scanner: its switch once installed; until then, the command that installs it and its guide. */
function ScannerRow({ scanner: s, after }: { scanner: ScannerSetting; after: () => void }) {
  const find = `security scanner ${s.id} ${s.name}`;
  if (s.installed && s.key)
    return <ConfigSwitch on={isNotOff} configKey={s.key} label={s.name} doc={s.about} find={find} after={after} />;
  if (s.installed)
    return (
      <Row label={s.name} doc={s.about} find={find} hint="Turned off with its plugin">
        <span className="text-caption text-ink-3">On</span>
      </Row>
    );
  return (
    <Row
      label={s.name}
      doc={s.about}
      find={find}
      hint={
        s.install
          ? "Not installed. Run this, then check again."
          : s.link
            ? "Not installed. Its guide says how."
            : "Its command isn't on your PATH."
      }
      wide={!!s.install}
    >
      {s.install || s.link ? (
        <div className="flex items-center gap-1">
          {s.install ? <CopyCommand command={s.install} /> : null}
          {s.link ? (
            <a
              href={s.link}
              target="_blank"
              rel="noreferrer"
              aria-label={`${s.name}'s install guide`}
              className={buttonLook("ghost", "sm")}
            >
              {s.install ? null : "Install guide"}
              <OpenNewWindow width={12} height={12} />
            </a>
          ) : null}
        </div>
      ) : (
        <span className="text-caption text-ink-3">Not found</span>
      )}
    </Row>
  );
}
