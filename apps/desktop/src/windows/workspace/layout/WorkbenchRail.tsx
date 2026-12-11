import { Image, Languages, MessageSquare, Moon, Plus, Radio, Settings2, Sun, Users, Wrench } from "lucide-react";
import { api } from "../../../api";
import { AgentIcon } from "../../../components/AgentBadge";
import { useI18n } from "../../../i18n";
import type { AgentKind } from "../../../types";
import { engineColor } from "./engineMeta";

export type RailArea = "sessions" | "group" | "media" | "tools" | "remote";

export interface QuotaRing {
  agent: AgentKind;
  label: string;
  kind: "pct" | "balance";
  value: number;
  display: string;
}

const CIRC = 2 * Math.PI * 11;

export function WorkbenchRail({ area, appearance, rings, busy, onArea, onCreate }: {
  area: RailArea;
  appearance: string;
  rings: QuotaRing[];
  busy: boolean;
  onArea: (next: RailArea) => void;
  onCreate: () => void;
}) {
  const { t, resolvedLang } = useI18n();
  const nextLang = resolvedLang === "zh-CN" ? "en" : resolvedLang === "en" ? "ja" : "zh-CN";
  const nextTheme = appearance === "light" ? "dark" : "light";
  const items: { id: RailArea; label: string; icon: typeof MessageSquare }[] = [
    { id: "sessions", label: t("workspace.rail_sessions"), icon: MessageSquare },
    { id: "group", label: t("workspace.rail_orchestrate"), icon: Users },
    { id: "media", label: t("workspace.media"), icon: Image },
    { id: "tools", label: t("workspace.tools"), icon: Wrench },
    { id: "remote", label: t("workspace.remote"), icon: Radio },
  ];

  return <aside className="wb-rail" aria-label={t("workspace.title")}>
    <div className="wb-rail-top">
      <div className="wb-rail-logo" title="Agent HUD"><span className="wb-dot" /></div>
      <button type="button" className="wb-rail-btn" title={t("workspace.managed_new")} aria-label={t("workspace.managed_new")} disabled={busy} onClick={onCreate}>
        <Plus size={17} />
      </button>
      <div className="wb-rail-sep" />
      {items.map(({ id, label, icon: Icon }) => <button key={id} type="button" className="wb-rail-btn"
        title={label} aria-label={label} aria-pressed={area === id} onClick={() => onArea(id)}>
        <Icon size={16} />
      </button>)}
    </div>
    <div className="wb-rail-bottom">
      {rings.length > 0 && <div className="wb-quota-stack">
        {rings.map(ring => {
          const offset = CIRC * (1 - Math.max(0, Math.min(100, ring.value)) / 100);
          return <button key={ring.agent} type="button" className="wb-quota-ring" title={`${ring.label}: ${ring.display}`}
            onClick={() => void api.openStatisticsWindow("sessions")}>
            <div className="wb-quota-inner">
              <svg viewBox="0 0 28 28" aria-hidden="true">
                <circle cx="14" cy="14" r="11" fill="none" stroke="var(--wb-line)" strokeWidth="2.4" />
                <circle cx="14" cy="14" r="11" fill="none" stroke={engineColor(ring.agent)} strokeWidth="2.4"
                  strokeDasharray={CIRC} strokeDashoffset={offset} strokeLinecap="round" transform="rotate(-90 14 14)" />
              </svg>
              <span className="wb-quota-icon"><AgentIcon agent={ring.agent} size={13} /></span>
            </div>
            <small>{ring.display}</small>
          </button>;
        })}
      </div>}
      <button type="button" className="wb-rail-btn" title={t("workspace.toggle_language")} aria-label={t("workspace.toggle_language")}
        onClick={() => void api.setLanguage(nextLang)}>
        <Languages size={15} />
      </button>
      <button type="button" className="wb-rail-btn" title={t("workspace.toggle_theme")} aria-label={t("workspace.toggle_theme")}
        onClick={() => void api.setAppearance(nextTheme)}>
        {appearance === "light" ? <Moon size={15} /> : <Sun size={15} />}
      </button>
      <button type="button" className="wb-rail-btn" title={t("workspace.harness")} aria-label={t("workspace.harness")}
        onClick={() => void api.openSettingsWindow("agents")}>
        <Settings2 size={15} />
      </button>
    </div>
  </aside>;
}
