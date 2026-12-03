import { BarChart3, Settings } from "lucide-react";
import { useI18n } from "../i18n";

interface Props {
  onOpenStats: () => void;
  onOpenSettings: () => void;
}

export function DrawerWindowActions({ onOpenStats, onOpenSettings }: Props) {
  const { t } = useI18n();
  return (
    <>
      <button
        type="button"
        onClick={onOpenStats}
        className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-sky-300 transition cursor-pointer"
        title={t("notch.open_stats")}
      >
        <BarChart3 className="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        onClick={onOpenSettings}
        className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-100 transition cursor-pointer"
        title={t("notch.open_settings")}
      >
        <Settings className="h-3.5 w-3.5" />
      </button>
    </>
  );
}
