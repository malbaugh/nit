import { detectPlatform } from "@tanstack/react-hotkeys";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import icon from "~/assets/icon.svg";
import { useUpdateProgress } from "~/modules/updates/ui/UpdateBadge";
import { IUpdateService, stepLabel } from "~/modules/updates/update-service";
import { type AboutNit, api } from "~/shared/server/api";
import { aboutQuery, queryClient } from "~/shared/server/query";
import { useService } from "~/shared/state/service";
import { setState, useStore } from "~/shared/state/state";
import { Button } from "~/ui/Button";
import { Switch } from "~/ui/Field";
import { Spinner } from "~/ui/marks";
import { Status } from "../controls/CheckAgain";
import { Card, Page, Pending, Row, Section } from "../controls/layout";
import { ConfigSwitch } from "../controls/Setting";
import { useSwitchNotSaved } from "./ai/Learned";

/** nit's icon in the menu bar, on a Mac: the server shows and removes it as this changes. */
function MenuBarIcon() {
  if (detectPlatform() !== "mac") return null;
  return (
    <ConfigSwitch
      configKey="appearance.menu-bar"
      label="Menu bar icon"
      doc="While nit's server runs: your reviews and what waits for you, a click away."
      find="status item tray panel mac"
      on={(v) => v !== false}
    />
  );
}

/** Whether nit's server stays up with no review open. */
function KeepRunning() {
  return (
    <ConfigSwitch
      configKey="server.keep-running"
      label="Keep running"
      doc="nit stays in the background with no review open, so its notifications keep coming."
      more="Off, it stops ten minutes after the last review closes."
      find="background daemon server idle quit stay"
      on={(v) => v !== false}
    />
  );
}

/** Whether nit installs a newer release itself. Only a nit that updates itself is asked. */
function AutoInstall() {
  return (
    <ConfigSwitch
      configKey="updates.auto-install"
      label="Install updates automatically"
      doc="A newer nit takes over once no AI job is running."
      more="It is fetched and checked in the background. Your pages load again onto it."
      find="auto update upgrade background unattended"
      after={() => void queryClient.invalidateQueries({ queryKey: aboutQuery.queryKey })}
    />
  );
}

const INSTALLED = {
  brew: "Installed with Homebrew.",
  binary: "Installed with install.sh.",
  source: "Built from source.",
};

/** Whether there is a newer nit, and installing it. */
function Updates({ about: a }: { about: AboutNit }) {
  const updates = useService(IUpdateService);
  const updateFailed = useStore((s) => s.updateFailed);
  useUpdateProgress();
  return (
    <Row
      label="Updates"
      doc={
        a.latest && a.install === "source"
          ? "This nit is built from source: git pull, then mise build."
          : "nit looks for a newer release every hour, and when it starts."
      }
      find="upgrade newer release latest"
      failed={updateFailed ? { said: updateFailed, retry: () => void updates.startUpdate() } : undefined}
    >
      <UpdateControl about={a} />
    </Row>
  );
}

/** The update under way, the one there is, or that there is none. */
function UpdateControl({ about: a }: { about: AboutNit }) {
  const updates = useService(IUpdateService);
  const updating = useStore((s) => s.updating);
  if (updating)
    return (
      <span className="flex items-center gap-2 text-body text-ink-2 tabular-nums">
        <Spinner />
        {stepLabel(updating, a.latest ?? "")}
      </span>
    );
  if (!a.latest)
    return (
      <Status
        tone={a.checks ? "bg-green" : "bg-ink-3"}
        text={a.checks ? "Up to date" : "Checks are off"}
        onCheck={() => api.about(true).then((now) => queryClient.setQueryData(aboutQuery.queryKey, now))}
      />
    );
  const notes = (
    <Button tone="ghost" onClick={() => updates.showNotes(a.version, a.latest, true)}>
      What's new
    </Button>
  );
  return a.install === "source" ? (
    <span className="flex items-center gap-2">
      <Status tone="bg-orange" text={`nit ${a.latest} is out`} />
      {notes}
    </span>
  ) : (
    <span className="flex items-center gap-1.5">
      {notes}
      <Button onClick={() => updates.startUpdate()}>Update to {a.latest}</Button>
    </span>
  );
}

function StartAtLogin({ about: a }: { about: AboutNit }) {
  const { refetch } = useQuery(aboutQuery);
  // The switch moves at once; the answer, or a failure, puts it where the server has it.
  const [flipped, setFlipped] = useState<boolean>();
  const notSaved = useSwitchNotSaved();
  const startAtLogin = async (on: boolean) => {
    setFlipped(on);
    try {
      await api.setLoginService(on);
    } catch (e) {
      notSaved("Start at login", on, e, () => void startAtLogin(on));
    }
    await refetch();
    setFlipped(undefined);
  };
  return (
    <Row
      label="Start at login"
      doc="nit is there when you log in."
      find="service launch boot background daemon startup"
    >
      <Switch on={flipped ?? a.service} onChange={(on) => void startAtLogin(on)} label="Start nit at login" />
    </Row>
  );
}

/** This nit: its version, a newer one, and whether it starts at login. */
export function About() {
  const q = useQuery(aboutQuery);
  const updates = useService(IUpdateService);
  const a = q.data;
  return (
    <Page
      title="About"
      about="This nit, and how it runs on your machine."
      mark={<img src={icon} alt="" width={20} height={20} className="size-5 shrink-0" />}
    >
      <Section>
        {a ? (
          <Card>
            <Row label="Version" doc={INSTALLED[a.install]} find="release build installed">
              <span className="font-mono text-body text-ink tabular-nums">{a.version}</span>
            </Row>
            <Updates about={a} />
            <Row
              label="Release notes"
              doc="What each version of nit brought."
              find="changelog what's new changes history"
            >
              <Button onClick={() => updates.showNotes(null, null)}>What's new</Button>
            </Row>
            <Row
              label="Report a problem"
              doc="Your version and system come with it."
              find="bug issue github debug information support help"
            >
              <Button onClick={() => setState({ report: { problem: null } })}>Report</Button>
            </Row>
            {a.install === "binary" ? <AutoInstall /> : null}
            <StartAtLogin about={a} />
            <KeepRunning />
            <MenuBarIcon />
          </Card>
        ) : q.isError ? (
          <Card>
            <Row label="Version" find="release build">
              <Status tone="bg-red" text="Couldn't be read" onCheck={() => void q.refetch()} />
            </Row>
          </Card>
        ) : (
          <Pending labels={["Version", "Updates", "Start at login"]} />
        )}
      </Section>
    </Page>
  );
}
