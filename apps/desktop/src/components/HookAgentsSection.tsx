import { useMemo, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Copy,
  Download,
  Search,
  Trash2,
} from "lucide-react";
import { useI18n } from "../i18n";
import type { AgentKind, HookConfigStatus } from "../types";
import { AgentIcon, getAgentMeta } from "./AgentBadge";

interface Props {
  hookConfigs: HookConfigStatus[];
  activeAgents: Set<AgentKind>;
  expandedHook: AgentKind | null;
  onToggleExpand: (agent: AgentKind | null) => void;
  onCopy: (text: string, label: string) => void;
  onInstall: (agent: AgentKind) => void;
  onUninstall: (agent: AgentKind) => void;
}

export function HookAgentsSection({
  hookConfigs,
  activeAgents,
  expandedHook,
  onToggleExpand,
  onCopy,
  onInstall,
  onUninstall,
}: Props) {
  const { t } = useI18n();
  const [query, setQuery] = useState("");
  const [showAll, setShowAll] = useState(false);

  const normalizedQuery = query.trim().toLowerCase();

  const { primary, secondary } = useMemo(() => {
    const matches = (cfg: HookConfigStatus) => {
      if (!normalizedQuery) return true;
      const meta = getAgentMeta(cfg.agent);
      return (
        meta.label.toLowerCase().includes(normalizedQuery) ||
        meta.family.toLowerCase().includes(normalizedQuery) ||
        cfg.agent.toLowerCase().includes(normalizedQuery)
      );
    };

    const filtered = hookConfigs.filter(matches);
    if (normalizedQuery) {
      return { primary: filtered, secondary: [] as HookConfigStatus[] };
    }

    const detected: HookConfigStatus[] = [];
    const others: HookConfigStatus[] = [];
    for (const cfg of filtered) {
      if (cfg.installed || cfg.file_exists || activeAgents.has(cfg.agent)) {
        detected.push(cfg);
      } else {
        others.push(cfg);
      }
    }
    return { primary: detected, secondary: others };
  }, [hookConfigs, activeAgents, normalizedQuery]);

  const displayed = showAll || normalizedQuery ? [...primary, ...secondary] : primary.length > 0 ? primary : secondary.slice(0, 6);
  const hiddenCount = normalizedQuery ? 0 : Math.max(0, hookConfigs.length - displayed.length);

  return (
    <section className="space-y-2.5">
      <div className="flex items-center gap-2">
        <div className="relative flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("hooks.search_placeholder")}
            className="w-full rounded-lg border border-slate-800 bg-slate-950/80 pl-8 pr-2.5 py-1.5 text-[11px] text-slate-100 placeholder-slate-500 focus:border-sky-400/60 focus:outline-none"
          />
        </div>
        {!normalizedQuery && (
          <span className="shrink-0 text-[10.5px] text-slate-400 tabular-nums">
            {t("hooks.detected_title", { count: primary.length })}
          </span>
        )}
      </div>

      {displayed.length === 0 ? (
        <div className="rounded-xl border border-dashed border-slate-800 bg-slate-900/40 px-3 py-5 text-center text-[11px] text-slate-500">
          {t("hooks.no_match")}
        </div>
      ) : (
        <div className="space-y-2">
          {displayed.map((cfg) => {
            const meta = getAgentMeta(cfg.agent);
            const isOpen = expandedHook === cfg.agent;
            return (
              <div
                key={cfg.agent}
                className="rounded-xl border border-slate-800 bg-slate-900/75 p-2.5"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span
                      className={`inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-semibold ring-1 shrink-0 ${meta.badgeBg} ${meta.badgeText} ${meta.ring}`}
                    >
                      <AgentIcon agent={cfg.agent} size={12} />
                      {meta.label}
                    </span>
                    {cfg.installed ? (
                      cfg.stale_path ? (
                        <span className="inline-flex items-center gap-1 text-[10.5px] text-amber-300 truncate">
                          <AlertTriangle className="h-3 w-3 shrink-0" />
                          {t("hooks.stale_path")}
                        </span>
                      ) : (
                        <span className="inline-flex items-center gap-1 text-[10.5px] text-emerald-300">
                          <CheckCircle2 className="h-3 w-3 shrink-0" />
                          {t("hooks.installed")}
                        </span>
                      )
                    ) : (
                      <span className="text-[10.5px] text-slate-400">
                        {t("hooks.not_installed")}
                      </span>
                    )}
                  </div>

                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      onClick={() => onCopy(cfg.preview_json, meta.label)}
                      className="inline-flex items-center gap-1 rounded-md border border-slate-700 bg-slate-800 hover:bg-slate-700 px-1.5 py-1 text-[10px] text-slate-200 cursor-pointer"
                    >
                      <Copy className="h-3 w-3" />
                      {t("hooks.copy_btn")}
                    </button>
                    <button
                      type="button"
                      onClick={() => onInstall(cfg.agent)}
                      className="inline-flex items-center gap-1 rounded-md bg-sky-500/85 hover:bg-sky-400 px-2 py-1 text-[10px] font-semibold text-slate-950 cursor-pointer"
                    >
                      <Download className="h-3 w-3" />
                      {t(cfg.installed ? "hooks.reinstall" : "hooks.install")}
                    </button>
                    {cfg.installed && (
                      <button
                        type="button"
                        onClick={() => onUninstall(cfg.agent)}
                        className="inline-flex items-center justify-center rounded-md border border-rose-500/35 bg-rose-500/15 hover:bg-rose-500/25 p-1 text-rose-200 cursor-pointer"
                        title={t("hooks.uninstall")}
                      >
                        <Trash2 className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                </div>

                <div
                  className="mt-1 truncate font-mono text-[10px] text-slate-400"
                  title={cfg.config_path}
                >
                  {cfg.config_path}
                </div>

                {cfg.note && (
                  <div className="mt-0.5 text-[10px] text-slate-400/90">
                    {cfg.note}
                  </div>
                )}

                <button
                  type="button"
                  onClick={() => onToggleExpand(isOpen ? null : cfg.agent)}
                  className="mt-1 text-[10px] text-sky-300 hover:underline cursor-pointer"
                >
                  {t("hooks.preview_json")}
                </button>

                {isOpen && (
                  <pre className="mt-1.5 max-h-40 overflow-auto hud-scroll rounded-lg border border-slate-800 bg-black/55 p-2 font-mono text-[10px] text-slate-300">
                    {cfg.preview_json}
                  </pre>
                )}
              </div>
            );
          })}
        </div>
      )}

      {!normalizedQuery && (hiddenCount > 0 || showAll) && (
        <button
          type="button"
          onClick={() => setShowAll((v) => !v)}
          className="w-full inline-flex items-center justify-center gap-1 rounded-xl border border-slate-800 bg-slate-900/75 hover:bg-slate-800/80 py-2 text-[11px] font-medium text-slate-300 transition cursor-pointer"
        >
          {showAll ? (
            <>
              <ChevronUp className="h-3.5 w-3.5" />
              {t("hooks.hide_other_agents")}
            </>
          ) : (
            <>
              <ChevronDown className="h-3.5 w-3.5" />
              {t("hooks.show_all_agents", {
                total: hookConfigs.length,
                more: hiddenCount,
              })}
            </>
          )}
        </button>
      )}
    </section>
  );
}
