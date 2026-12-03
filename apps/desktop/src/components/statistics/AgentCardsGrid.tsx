import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";
import { AgentIcon, getAgentMeta } from "../AgentBadge";
import { useI18n } from "../../i18n";
import type { AgentKind, StatisticsResponse } from "../../types";
import { AgentDetailCard } from "./AgentDetailCard";
import { pickLang } from "./statsHelpers";

const STORAGE_KEY = "agent_hud_stats_hidden_agents_v1";

function loadHidden(): string[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export interface AgentCardsGridProps {
  data: StatisticsResponse | null;
  excludeCacheRead: boolean;
  light: boolean;
}

export function AgentCardsGrid({
  data,
  excludeCacheRead,
  light,
}: AgentCardsGridProps) {
  const { t, resolvedLang } = useI18n();
  const [hidden, setHidden] = useState<string[]>(loadHidden);
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [menuOpen]);

  const allAgents = data?.agent_details ?? [];
  const visible = allAgents.filter((a) => !hidden.includes(a.agent));
  const totalTokens = Math.max(1, data?.selected_tokens ?? 0);

  const toggleAgent = (id: string) => {
    setHidden((prev) => {
      const next = prev.includes(id)
        ? prev.filter((x) => x !== id)
        : [...prev, id];
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
      } catch {}
      return next;
    });
  };

  const showAll = () => {
    setHidden([]);
    try {
      localStorage.removeItem(STORAGE_KEY);
    } catch {}
  };

  const countLabel = pickLang(
    resolvedLang,
    `显示 ${visible.length} 个`,
    `${visible.length} shown`,
    `${visible.length} 件表示`,
  );

  return (
    <section className="grid gap-3 min-w-0">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-[14px] font-semibold">{t("stats.by_agent_title")}</h2>

        {data && allAgents.length > 0 && (
          <div ref={menuRef} className="relative">
            <button
              type="button"
              onClick={() => setMenuOpen((o) => !o)}
              className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11.5px] transition cursor-pointer hover:opacity-80"
              style={{ color: "var(--hud-text-muted)" }}
            >
              <span>{countLabel}</span>
              <ChevronDown className="h-3 w-3" />
            </button>

            {menuOpen && (
              <div
                className="absolute right-0 mt-1 w-48 rounded-lg border p-1 shadow-xl z-30"
                style={{
                  backgroundColor: "var(--hud-popover)",
                  borderColor: "var(--hud-border)",
                }}
              >
                <button
                  type="button"
                  onClick={() => {
                    showAll();
                    setMenuOpen(false);
                  }}
                  className="flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-[12px] cursor-pointer hover:opacity-85"
                  style={{ color: "var(--hud-text)" }}
                >
                  <span>{pickLang(resolvedLang, "显示全部", "Show all", "すべて表示")}</span>
                  {hidden.length === 0 && <Check className="h-3.5 w-3.5 text-[#32d583]" />}
                </button>
                <div
                  className="my-1 border-t"
                  style={{ borderColor: "var(--hud-border-subtle)" }}
                />
                {allAgents.map((a) => {
                  const shown = !hidden.includes(a.agent);
                  return (
                    <button
                      key={a.agent}
                      type="button"
                      onClick={() => toggleAgent(a.agent)}
                      className="flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-left text-[12px] cursor-pointer hover:opacity-85"
                      style={{ color: "var(--hud-text)" }}
                    >
                      <span className="flex items-center gap-2 min-w-0">
                        <AgentIcon agent={a.agent as AgentKind} size={13} light={light} />
                        <span className="truncate">{getAgentMeta(a.agent).label}</span>
                      </span>
                      {shown && <Check className="h-3.5 w-3.5 shrink-0 text-[#32d583]" />}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        )}
      </div>

      {!data ? (
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
          {[0, 1, 2].map((i) => (
            <div key={i} className="hud-settings-card h-[210px] animate-pulse p-4" />
          ))}
        </div>
      ) : visible.length === 0 ? (
        <div className="py-4 text-[12px]" style={{ color: "var(--hud-text-muted)" }}>
          {t("ledger.no_data")}
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
          {visible.map((detail) => (
            <AgentDetailCard
              key={detail.agent}
              detail={detail}
              totalTokens={totalTokens}
              excludeCacheRead={excludeCacheRead}
              light={light}
            />
          ))}
        </div>
      )}
    </section>
  );
}
