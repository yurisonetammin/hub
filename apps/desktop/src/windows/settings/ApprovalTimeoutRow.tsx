import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import { SettingsRow, SettingsSection } from "./settingsShared";

const CHOICES = [60, 180, 300, 600, 1800, 3600] as const;

export function ApprovalTimeoutRow({ snapshot, onToast }: { snapshot: HudSnapshotEx; onToast: (msg: string) => void }) {
  const { t } = useI18n();
  const selected = nearest(snapshot.config.approval_timeout_secs);
  return (
    <SettingsSection title={t("clients.timeout_title")}>
      <SettingsRow title={t("clients.timeout_title")} subtitle={t("clients.timeout_effective", { minutes: String(selected / 60) })}>
        <label className="sr-only" htmlFor="approval-timeout">{t("clients.timeout_title")}</label>
        <select
          id="approval-timeout"
          value={selected}
          className="rounded-md border px-2 py-1 text-[12px]"
          style={{ borderColor: "var(--hud-border)", background: "var(--hud-card)", color: "var(--hud-text)" }}
          onChange={(event) => {
            void api.updateHudSettings({ approval_timeout_secs: Number(event.target.value) }).catch((err) => onToast(String(err)));
          }}
        >
          {CHOICES.map((secs) => (
            <option key={secs} value={secs}>{t("clients.timeout_choice", { minutes: String(secs / 60) })}</option>
          ))}
        </select>
      </SettingsRow>
    </SettingsSection>
  );
}

function nearest(secs: number): number {
  return CHOICES.reduce((best, choice) => Math.abs(choice - secs) < Math.abs(best - secs) ? choice : best, CHOICES[0]);
}
