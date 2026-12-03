import { Copy, Settings, BarChart3 } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";

export function ProviderQuickActions({ label, onStats }: { label: string; onStats?: () => void }) {
  const { t } = useI18n();
  const button = "inline-flex h-5 w-5 items-center justify-center rounded cursor-pointer";
  return (
    <span className="inline-flex items-center gap-0.5" role="group" aria-label={label}>
      <button type="button" className={button} aria-label={t("clients.open_stats")} onClick={onStats}>
        <BarChart3 className="h-3 w-3" />
      </button>
      <button type="button" className={button} aria-label={t("settings.sidebar_agents")} onClick={() => void api.openSettingsWindow("agents")}>
        <Settings className="h-3 w-3" />
      </button>
      <button
        type="button"
        className={button}
        aria-label={t("hooks.copy_btn")}
        onClick={() => void navigator.clipboard.writeText(label)}
      >
        <Copy className="h-3 w-3" />
      </button>
    </span>
  );
}
