import { Popover } from "@base-ui/react/popover";
import { INavigationService } from "~/modules/review/navigation-service";
import type { TrivyFinding, TrivyScan } from "~/shared/server/answers";
import type { TrivyVerdict } from "~/shared/server/types";
import { IPreferencesService } from "~/shared/services/preferences-service";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Button, buttonLook } from "~/ui/Button";
import { Download, OpenNewWindow, ShieldCheck, ShieldWarning, WarningCircle } from "~/ui/icons";
import { POPUP } from "~/ui/Menu";
import { Spinner, statusItem, useAfter } from "~/ui/marks";
import { byVerdict, countOf, ITrivyService, LEVEL_INK, LEVEL_WORDS, verdictOf, verdictsSaid } from "../trivy-service";
import { VerdictLine } from "./TrivyNote";

/** A scan quicker than this shows nothing while it runs. */
const SHOW_SCANNING_AFTER_MS = 400;
const INSTALL = "https://trivy.dev/latest/getting-started/installation/";

/**
 * Trivy in the status bar: scanning, then what it found, coloured by the worst. Nothing shows when
 * Trivy is off or not installed, unless you asked for a scan: then it says why, and the way on.
 */
export function TrivyStatus() {
  const scan = useStore((s) => s.trivy);
  const open = useStore((s) => s.trivyOpen);
  const shown = useAfter((scan?.startedAt ?? 0) + SHOW_SCANNING_AFTER_MS);
  const trivy = useService(ITrivyService);
  if (!scan) return null;
  const isQuiet = scan.state === "off" || scan.state === "missing" || (scan.state === "running" && !shown);
  if (isQuiet && !open) return null;
  return (
    <Popover.Root open={open} onOpenChange={(isOpen) => trivy.show(isOpen)}>
      <Popover.Trigger className={statusItem(toneOf(scan))} aria-label={`Trivy: ${said(scan)}`}>
        {scan.state === "running" ? <Spinner className="size-3" /> : <Mark scan={scan} />}
        <span className="truncate">{said(scan)}</span>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="top" align="end" sideOffset={6} collisionPadding={8} className="z-50">
          <Popover.Popup className={`flex max-h-[min(480px,70vh)] w-[min(400px,calc(100vw-16px))] flex-col ${POPUP}`}>
            <Body scan={scan} />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

function said(scan: TrivyScan) {
  switch (scan.state) {
    case "running":
      return "Scanning";
    case "done":
      return scan.findings.length
        ? `${scan.findings.length} ${scan.findings.length === 1 ? "finding" : "findings"}`
        : "No findings";
    case "failed":
      return "Trivy failed";
    case "missing":
      return "Trivy isn't installed";
    case "needs_database":
      return "Trivy needs its database";
    case "off":
      return "Trivy is off";
  }
}

function toneOf(scan: TrivyScan) {
  if (scan.state === "failed") return "text-orange-ink";
  const worst = scan.state === "done" ? scan.findings[0] : undefined;
  return worst && worst.severity !== "low" ? LEVEL_INK[worst.severity] : undefined;
}

function Mark({ scan }: { scan: TrivyScan }) {
  if (scan.state === "failed") return <WarningCircle width={12} height={12} />;
  if (scan.state === "needs_database") return <Download width={12} height={12} />;
  if (scan.state === "done" && !scan.findings.length) return <ShieldCheck width={12} height={12} />;
  return <ShieldWarning width={12} height={12} />;
}

function Body({ scan }: { scan: TrivyScan }) {
  const trivy = useService(ITrivyService);
  const preferences = useService(IPreferencesService);
  const again = (
    <Button tone={scan.state === "failed" ? "primary" : "secondary"} onClick={() => trivy.scan()}>
      Scan again
    </Button>
  );
  switch (scan.state) {
    case "off":
      return (
        <Card
          title="Trivy is off"
          detail="Turned on, it scans each review for vulnerabilities, secrets and misconfigurations."
        >
          <Button
            tone="primary"
            onClick={() => {
              preferences.updatePreferences({ trivy: true });
              return trivy.scan();
            }}
          >
            Turn on
          </Button>
        </Card>
      );
    case "missing":
      return (
        <Card title="Trivy isn't installed" detail="Once it's on your PATH, nit scans each review with it.">
          <a href={INSTALL} target="_blank" rel="noreferrer" className={buttonLook("ghost")}>
            Install Trivy
            <OpenNewWindow width={12} height={12} />
          </a>
          {again}
        </Card>
      );
    case "needs_database":
      return (
        <Card
          title="Download Trivy's database?"
          detail="Trivy needs its vulnerability database to check dependencies: about 2 GB on disk, kept up to date. Once it's there, nit scans each review."
        >
          <Button tone="ghost" onClick={() => trivy.show(false)}>
            Not now
          </Button>
          <Button tone="primary" onClick={() => trivy.download()}>
            Download and scan
          </Button>
        </Card>
      );
    case "running":
      return (
        <Card title="Scanning with Trivy" detail="Its findings show here and on the changed lines.">
          <Spinner className="size-3" />
        </Card>
      );
    case "failed":
      return (
        <Card title="Trivy failed" detail={scan.error ?? "It stopped without saying why."}>
          {again}
        </Card>
      );
    case "done":
      return <Findings scan={scan} again={again} />;
  }
}

function Card({ title, detail, children }: { title: string; detail: string; children: React.ReactNode }) {
  return (
    <div className="p-3">
      <Popover.Title className="text-body font-medium text-ink">{title}</Popover.Title>
      <Popover.Description className="mt-0.5 text-caption text-pretty wrap-anywhere text-ink-2">
        {detail}
      </Popover.Description>
      <div className="mt-3 flex items-center justify-end gap-1.5">{children}</div>
    </div>
  );
}

function Findings({ scan, again }: { scan: TrivyScan; again: React.ReactNode }) {
  const verdicts = useStore((s) => s.data?.coreview?.trivy);
  const elsewhere = scan.outside ? `${scan.outside} more in files this change leaves alone` : null;
  const judged = verdictsSaid(scan.findings, verdicts);
  return (
    <>
      <div className="shrink-0 px-3 pt-3 pb-2">
        <Popover.Title className="text-body font-medium text-ink">
          {scan.findings.length ? countOf(scan.findings) : "Nothing found in the changed files"}
        </Popover.Title>
        {judged || elsewhere ? (
          <Popover.Description className="mt-0.5 text-caption text-ink-3">
            {[judged, elsewhere].filter(Boolean).join(" · ")}
          </Popover.Description>
        ) : null}
      </div>
      {scan.findings.length ? (
        <ul className="min-h-0 flex-1 overflow-y-auto overscroll-y-none border-y border-line-soft py-1">
          {byVerdict(scan.findings, verdicts).map((f) => (
            <Finding key={`${f.rule}·${f.path}·${f.line}`} finding={f} verdict={verdictOf(verdicts, f)} />
          ))}
        </ul>
      ) : null}
      <div className="flex shrink-0 items-center justify-between gap-2 px-3 py-2">
        <span className="text-caption text-ink-3 tabular-nums">
          {scan.tookMs === null ? null : `Trivy took ${(scan.tookMs / 1000).toFixed(1)} s`}
        </span>
        {again}
      </div>
    </>
  );
}

function Finding({ finding: f, verdict }: { finding: TrivyFinding; verdict: TrivyVerdict | null }) {
  const navigation = useService(INavigationService);
  const trivy = useService(ITrivyService);
  return (
    <li>
      <button
        type="button"
        onClick={() => {
          trivy.show(false);
          navigation.openLocation({ path: f.path, line: f.line });
        }}
        className="flex w-full min-w-0 flex-col gap-0.5 px-3 py-1.5 text-left outline-none hover:bg-hover focus-visible:bg-hover"
      >
        <span className="flex min-w-0 items-baseline gap-2">
          <span className={`w-14 shrink-0 text-caption font-medium ${LEVEL_INK[f.severity]}`}>
            {LEVEL_WORDS[f.severity]}
          </span>
          <span className={`min-w-0 truncate text-body ${verdict?.matters === false ? "text-ink-2" : "text-ink"}`}>
            {f.title}
          </span>
        </span>
        <span className="flex min-w-0 gap-2 pl-16 text-caption text-ink-3">
          <span className="min-w-0 truncate font-mono">
            {f.path}:{f.line}
          </span>
          <span className="shrink-0">{f.rule}</span>
        </span>
        <VerdictLine verdict={verdict} className="pl-16" />
      </button>
    </li>
  );
}
