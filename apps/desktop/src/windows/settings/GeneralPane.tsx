import { useEffect, useState } from "react";
import { api } from "../../api";
import { agentTools } from "../../agentToolsApi";
import type { AppearanceMode } from "../../appearance";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import { playChime } from "../../sound";
import { THEME_PRESETS } from "../../theme";
import type { LanguagePref, QuotaDisplay, ThemePreset } from "../../types";
import { AllowRulesSection } from "./AllowRulesSection";
import { ApprovalTimeoutRow } from "./ApprovalTimeoutRow";
import { HotkeysSection } from "./HotkeysSection";
import {
  SegmentedControl,
  SettingsRow,
  SettingsSection,
  SettingsSwitchRow,
} from "./settingsShared";

interface Props {
  snapshot: HudSnapshotEx;
  onToast: (msg: string) => void;
}

const LANG_OPTIONS: ReadonlyArray<readonly [LanguagePref, string]> = [
  ["system", "rules.lang_system"],
  ["zh-CN", "rules.lang_zh"],
  ["en", "rules.lang_en"],
  ["ja", "rules.lang_ja"],
];

export function GeneralPane({ snapshot, onToast }: Props) {
  const { t } = useI18n();
  const cfg = snapshot.config;
  const appearance: AppearanceMode = cfg.appearance ?? "system";
  const quotaDisplay: QuotaDisplay = cfg.quota_display ?? "used";

  const [autostart, setAutostart] = useState(false);
  const [autostartBusy, setAutostartBusy] = useState(false);

  useEffect(() => {
    void api.getAutostartStatus().then(setAutostart).catch(() => {});
  }, []);

  const toggleAutostart = async (next: boolean) => {
    if (autostartBusy) return;
    setAutostartBusy(true);
    try {
      const updated = await api.setAutostart(next);
      setAutostart(updated);
      onToast(
        t(updated ? "rules.toast_autostart_on" : "rules.toast_autostart_off"),
      );
    } catch (err) {
      onToast(String(err));
    } finally {
      setAutostartBusy(false);
    }
  };

  return (
    <div className="space-y-6">
      <SettingsSection title={t("rules.appearance_title")}>
        <SettingsRow title={t("settings.appearance_mode_title")}>
          <SegmentedControl<AppearanceMode>
            ariaLabel={t("settings.appearance_mode_title")}
            value={appearance}
            options={[
              ["system", t("settings.appearance_system")],
              ["light", t("settings.appearance_light")],
              ["dark", t("settings.appearance_dark")],
            ]}
            onChange={(mode) => {
              void api.updateVisualConfig({ appearance: mode });
              onToast(t(`settings.appearance_${mode}`));
            }}
          />
        </SettingsRow>

        <SettingsRow title={t("rules.theme")}>
          <div className="flex flex-wrap items-center justify-end gap-1.5">
            {(Object.keys(THEME_PRESETS) as ThemePreset[]).map((preset) => {
              const tk = THEME_PRESETS[preset];
              const active = cfg.theme === preset;
              return (
                <button
                  key={preset}
                  type="button"
                  onClick={() => {
                    void api.updateVisualConfig({ theme: preset });
                    onToast(`${t("rules.theme")}: ${t(`theme.${preset}`)}`);
                  }}
                  className="inline-flex items-center gap-1.5 rounded-md border px-2 py-1 text-[11.5px] transition cursor-pointer"
                  style={{
                    borderColor: active
                      ? "var(--hud-accent)"
                      : "var(--hud-border-subtle)",
                    backgroundColor: active
                      ? "var(--hud-accent-soft)"
                      : "var(--hud-surface-muted)",
                    color: "var(--hud-text)",
                  }}
                >
                  <span
                    className="h-2.5 w-2.5 rounded-full"
                    style={{ backgroundColor: tk.accentHex }}
                  />
                  <span>{t(`theme.${preset}`)}</span>
                </button>
              );
            })}
          </div>
        </SettingsRow>

        <SettingsRow title={t("rules.language")}>
          <SegmentedControl<LanguagePref>
            ariaLabel={t("rules.language")}
            value={cfg.language}
            options={LANG_OPTIONS.map(([val, key]) => [val, t(key)] as const)}
            onChange={(lang) => {
              void api.setLanguage(lang).then(() => onToast(t("rules.toast_lang")));
            }}
          />
        </SettingsRow>

        <SettingsRow title={t("quota.display")}>
          <SegmentedControl<QuotaDisplay>
            ariaLabel={t("quota.display")}
            value={quotaDisplay}
            options={[
              ["used", t("quota.display_used")],
              ["remaining", t("quota.display_left")],
            ]}
            onChange={(mode) => void api.updateVisualConfig({ quota_display: mode })}
          />
        </SettingsRow>
      </SettingsSection>

      <SettingsSection title={t("rules.prefs_title")}>
        <SettingsSwitchRow
          label={t("rules.autostart")}
          description={t("rules.autostart_desc")}
          checked={autostart}
          disabled={autostartBusy}
          onChange={(next) => void toggleAutostart(next)}
        />
        <SettingsSwitchRow
          label={t("rules.sound")}
          description={t("rules.sound_desc")}
          checked={cfg.sound_enabled}
          onChange={(next) => void api.updateHudSettings({ sound_enabled: next })}
          extra={
            <button
              type="button"
              onClick={() => playChime("approval_requested", false)}
              className="rounded-md border px-2 py-0.5 text-[11px] cursor-pointer"
              style={{
                borderColor: "var(--hud-border)",
                backgroundColor: "var(--hud-surface-muted)",
                color: "var(--hud-text-secondary)",
              }}
            >
              {t("rules.audition")}
            </button>
          }
        />
        <SettingsSwitchRow
          label={t("rules.toast")}
          description={t("rules.toast_desc")}
          checked={cfg.toast_enabled}
          onChange={(next) => void api.updateHudSettings({ toast_enabled: next })}
          extra={
            <button
              type="button"
              onClick={() => {
                void api.testToastNotification();
                onToast(t("rules.toast_sent"));
              }}
              className="rounded-md border px-2 py-0.5 text-[11px] cursor-pointer"
              style={{
                borderColor: "var(--hud-border)",
                backgroundColor: "var(--hud-surface-muted)",
                color: "var(--hud-text-secondary)",
              }}
            >
              {t("rules.test_btn")}
            </button>
          }
        />
        <SettingsSwitchRow
          label={t("tray.dnd")}
          description={t(cfg.dnd ? "drawer.dnd_on" : "drawer.dnd_off")}
          checked={cfg.dnd}
          onChange={() => void api.toggleDnd()}
        />
        <SettingsSwitchRow
          label={t("tools.clipboard_watch")}
          checked={cfg.clipboard_watch}
          onChange={(next) => void agentTools.setClipboardWatch(next)}
        />
        <SettingsSwitchRow
          label={t("rules.safe_mode")}
          description={t("rules.safe_mode_desc")}
          checked={cfg.auto_approve_safe}
          onChange={(next) => void api.updateHudSettings({ auto_approve_safe: next })}
        />
      </SettingsSection>

      <ApprovalTimeoutRow snapshot={snapshot} onToast={onToast} />
      <AllowRulesSection snapshot={snapshot} onToast={onToast} />
      <HotkeysSection snapshot={snapshot} onToast={onToast} />
    </div>
  );
}
