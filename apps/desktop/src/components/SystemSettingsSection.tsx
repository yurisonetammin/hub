import { useEffect, useState } from "react";
import { Globe, Shield } from "lucide-react";
import { api } from "../api";
import { useI18n } from "../i18n";
import type { LanguagePref } from "../types";

interface Props {
  language: LanguagePref;
  webviewRecoveries?: number;
  onToast: (msg: string) => void;
}

const LANG_OPTIONS: Array<{ value: LanguagePref; labelKey: string }> = [
  { value: "system", labelKey: "rules.lang_system" },
  { value: "zh-CN", labelKey: "rules.lang_zh" },
  { value: "en", labelKey: "rules.lang_en" },
  { value: "ja", labelKey: "rules.lang_ja" },
];

export function SystemSettingsSection({
  language,
  webviewRecoveries = 0,
  onToast,
}: Props) {
  const { t } = useI18n();
  const [autostart, setAutostart] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void api.getAutostartStatus().then(setAutostart).catch(() => {});
  }, []);

  const toggleAutostart = async () => {
    if (busy) return;
    setBusy(true);
    try {
      const next = await api.setAutostart(!autostart);
      setAutostart(next);
      onToast(t(next ? "rules.toast_autostart_on" : "rules.toast_autostart_off"));
    } catch (err) {
      onToast(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="rounded-xl border border-slate-800 bg-slate-900/75 p-3 space-y-2.5">
      <div className="flex items-center gap-1.5 text-xs font-semibold text-slate-100">
        <Globe className="h-3.5 w-3.5 text-sky-400" />
        <span>{t("rules.system_title")}</span>
      </div>

      {/* Language selector */}
      <div className="space-y-1">
        <div className="text-[11px] text-slate-400">{t("rules.language")}</div>
        <div className="grid grid-cols-4 gap-1">
          {LANG_OPTIONS.map((opt) => {
            const active = language === opt.value;
            return (
              <button
                key={opt.value}
                type="button"
                onClick={() => {
                  void api.setLanguage(opt.value).then(() => {
                    onToast(t("rules.toast_lang"));
                  });
                }}
                className={`rounded-lg border px-1.5 py-1.5 text-[10.5px] font-medium transition cursor-pointer ${
                  active
                    ? "border-sky-400/60 bg-sky-500/20 text-sky-100"
                    : "border-slate-800 bg-slate-950/70 text-slate-400 hover:text-slate-200"
                }`}
              >
                {t(opt.labelKey)}
              </button>
            );
          })}
        </div>
      </div>

      {/* Launch at login */}
      <div className="flex items-center justify-between gap-2 text-[11.5px] pt-1.5 border-t border-slate-800/70">
        <div>
          <div className="text-slate-200">{t("rules.autostart")}</div>
          <div className="text-[10.5px] text-slate-400">{t("rules.autostart_desc")}</div>
        </div>
        <button
          type="button"
          disabled={busy}
          onClick={() => void toggleAutostart()}
          className={`rounded-md px-2.5 py-1 text-[10.5px] font-semibold cursor-pointer ${
            autostart
              ? "bg-emerald-500/85 text-slate-950"
              : "bg-slate-800 text-slate-400"
          }`}
        >
          {t(autostart ? "rules.enabled" : "rules.disabled")}
        </button>
      </div>

      {/* Runtime hardening & resilience summary */}
      <div className="rounded-lg border border-emerald-500/25 bg-emerald-950/25 px-2.5 py-2 space-y-0.5 text-[10.5px]">
        <div className="flex items-center gap-1.5 font-semibold text-emerald-300">
          <Shield className="h-3.5 w-3.5" />
          <span>{t("rules.resilience_title")}</span>
        </div>
        <div className="text-slate-300">{t("rules.resilience_desc")}</div>
        <div className="tabular-nums text-slate-400">
          {t("rules.webview_recoveries", { count: webviewRecoveries })}
        </div>
      </div>
    </section>
  );
}
