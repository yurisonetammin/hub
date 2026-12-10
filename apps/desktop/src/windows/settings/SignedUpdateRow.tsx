import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { RefreshCw } from "lucide-react";
import { useI18n } from "../../i18n";
import { SettingsRow, SettingsStatusPill, SettingsSwitchRow } from "./settingsShared";

type Update =
  | { status: "unconfigured" | "portable" | "current" }
  | { status: "available"; version: string; notes?: string };

export function SignedUpdateRow({ automatic }: { automatic: boolean }) {
  const { t } = useI18n();
  const [update, setUpdate] = useState<Update>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    invoke<Update>("check_update", { force: false }).then(
      (value) => { if (active) setUpdate(value); },
      (reason: unknown) => { if (active) setError(String(reason)); },
    );
    return () => { active = false; };
  }, []);

  const run = async (install: boolean) => {
    setBusy(true);
    setError("");
    try {
      if (install && update?.status === "available") {
        await invoke("install_update", { version: update.version });
      } else {
        setUpdate(await invoke<Update>("check_update", { force: true }));
      }
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };

  const unavailable = update?.status === "unconfigured" || update?.status === "portable";
  const available = update?.status === "available" ? update : null;
  const detail = available
    ? `v${available.version}${available.notes ? ` · ${available.notes.slice(0, 300)}` : ""}`
    : t(`settings.signed_update_${update?.status ?? "checking"}`);

  const toggleAutomatic = async (enabled: boolean) => {
    setError("");
    try {
      await invoke("set_automatic_updates", { enabled });
    } catch (reason) {
      setError(String(reason));
    }
  };
  return (<>
    <SettingsRow
      title={t("settings.signed_update_title")}
      subtitle={error || detail}
      icon={<RefreshCw className="h-4 w-4" />}
    >
      {unavailable ? <SettingsStatusPill tone="neutral">—</SettingsStatusPill> : (
        <div className="flex shrink-0 gap-1.5">
          <button type="button" className="hud-settings-card px-2 py-1 text-xs" disabled={busy} onClick={() => void run(false)}>
            {t("settings.signed_update_check")}
          </button>
          {available && (
            <button type="button" className="hud-settings-card px-2 py-1 text-xs" disabled={busy} onClick={() => void run(true)}>
              {t("settings.signed_update_install")}
            </button>
          )}
        </div>
      )}
    </SettingsRow>
    {update && !unavailable && (
      <SettingsSwitchRow label={t("settings.signed_update_automatic")} description={t("settings.signed_update_automatic_hint")}
        checked={automatic} onChange={(enabled) => void toggleAutomatic(enabled)} />
    )}
  </>);
}
