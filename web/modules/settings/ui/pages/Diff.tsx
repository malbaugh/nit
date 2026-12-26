import { IPreferencesService } from "~/shared/services/preferences-service";
import { useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Select } from "~/ui/Select";
import { type Def, LEAVE_OUT, PRESETS, presetOf, SET_ASIDE, SETTINGS } from "../../settings-defs";
import { Card, Example, Page, Section } from "../controls/layout";
import { Patterns } from "../controls/Patterns";
import { Setting } from "../controls/Setting";
import { ChangeSample, NoiseSample } from "../SettingsPreview";

/** A left-out kind of change, dimmed while its switch leaves it out. */
function NoiseExample({ id, def }: { id: string; def: Def }) {
  return <NoiseSample id={id} out={useStore(def.get) === true} />;
}

export function Diff() {
  const preferences = useService(IPreferencesService);
  const p = useStore((s) => s.prefs);
  const preset = presetOf(p);
  return (
    <Page
      title="Diff"
      about="How a change is drawn, and what is kept out of your way."
      action={
        <Select
          label="Preset"
          prefix="Preset"
          value={preset}
          options={preset === "custom" ? [...PRESETS, { value: "custom", label: "Custom" }] : PRESETS}
          onChange={(v) => preferences.updatePreferences(PRESETS.find((x) => x.value === v)?.set ?? {})}
        />
      }
    >
      <Section>
        <Card>
          <Setting def={SETTINGS.layout} />
          <Setting def={SETTINGS.indicators} />
          <Setting def={SETTINGS.inlineChanges} />
          <Setting def={SETTINGS.wrap} />
          <Example>
            <ChangeSample />
          </Example>
        </Card>
      </Section>
      <Section title="Finding your place" about="What helps you in a long file">
        <Card>
          <Setting def={SETTINGS.minimap} />
          <Setting def={SETTINGS.stickyScroll} />
        </Card>
      </Section>
      <Section title="Security" about="What Trivy finds in the changed files">
        <Card>
          <Setting def={SETTINGS.trivy} />
          <Setting def={SETTINGS.trivySeverity} />
        </Card>
      </Section>
      <Section title="Leave out" about="Changes that alter nothing you need to read">
        <Card>
          {LEAVE_OUT.map(({ id, def }) => (
            <Setting key={id} def={def} example={<NoiseExample id={id} def={def} />} />
          ))}
        </Card>
      </Section>
      <Section title="Set aside" about="Files kept out of the list; search and links still open them">
        <Card>
          {SET_ASIDE.map((def) => {
            // Generated, tests and docs take your own patterns: files.generated beside diff.hide.generated.
            const kind = def.configKey?.replace("diff.hide.", "");
            const yours = kind && kind !== "viewed" ? `files.${kind}` : undefined;
            return (
              <Setting
                key={def.label}
                def={def}
                before={yours ? <Patterns label={def.label} configKey={yours} /> : undefined}
              />
            );
          })}
        </Card>
      </Section>
    </Page>
  );
}
