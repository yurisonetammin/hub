import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useI18n } from "../../../i18n";
import {
  SettingsSection,
  SettingsStatusPill,
  SettingsSwitchRow,
} from "../settingsShared";

type AcrylicState = "off" | "on" | "partial" | "failed";

/**
 * Windows Acrylic, kept experimental on purpose.
 *
 * The switch is off by default and is **not** persisted: nothing re-applies the
 * backdrop at launch, so a failure can never leak into the main HUD. The
 * backend entry point is the already-registered `open_settings_window` command
 * carrying an optional `acrylic` flag (`standalone_windows::apply_acrylic`).
 *
 * Real-machine verification (narrow window, focus, accessibility tree, HUD
 * clicks, with the switch off and on) is still outstanding.
 */
export function AcrylicExperimentalSection() {
  const { t } = useI18n();
  const [enabled, setEnabled] = useState(false);
  const [state, setState] = useState<AcrylicState>("off");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const apply = async (next: boolean) => {
    setBusy(true);
    setError(null);
    try {
      const result = await invoke<{applied: number; total: number}>("open_settings_window", {acrylic: next});
      if (result.applied === 0) {
        setState("failed");
      } else {
        setEnabled(next);
        setState(result.applied === result.total ? (next ? "on" : "off") : "partial");
      }
    } catch (err) {
      setState("failed");
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <SettingsSection
      title={t("settings.acrylic_title")}
      description={t("settings.acrylic_desc")}
      action={
        <SettingsStatusPill tone={state === "on" ? "green" : state === "failed" ? "red" : state === "partial" ? "amber" : "neutral"}>
          {t(`settings.acrylic_status_${state}`)}
        </SettingsStatusPill>
      }
    >
      <SettingsSwitchRow
        label={t("settings.acrylic_toggle")}
        description={t("settings.acrylic_hint")}
        checked={enabled}
        disabled={busy}
        onChange={(next) => void apply(next)}
      />
      {error && (
        <p role="alert" className="px-3.5 pb-2 text-[11px] text-rose-400">
          {error}
        </p>
      )}
    </SettingsSection>
  );
}
