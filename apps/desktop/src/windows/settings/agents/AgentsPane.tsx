import { useEffect, useMemo, useRef, useState } from "react";
import { ChevronRight, Search } from "lucide-react";
import { api } from "../../../api";
import { AgentIcon } from "../../../components/AgentBadge";
import { MessagingSettings } from "../../../components/MessagingSettings";
import { useI18n } from "../../../i18n";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { HookConfigStatus } from "../../../types";
import { CollapsibleCard, SettingsSection, SettingsStatusPill, pickText } from "../settingsShared";
import { ClientDetail } from "./ClientDetail";
import { vendorLabel, type ClientCard } from "./clientModel";

export function AgentsPane({
  snapshot,
  hookConfigs,
  onRefreshDiagnostics,
  onToast,
}: {
  snapshot: HudSnapshotEx;
  hookConfigs: HookConfigStatus[];
  onRefreshDiagnostics: () => Promise<void>;
  onToast: (msg: string) => void;
}) {
  const { t, resolvedLang } = useI18n();
  const [cards, setCards] = useState<ClientCard[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [error, setError] = useState("");
  const polls = useRef(0);

  const reload = async () => {
    try {
      setCards(await api.listClientCards());
      setError("");
    } catch (err) {
      setError(String(err));
    }
  };

  useEffect(() => {
    void reload();
  }, [snapshot.generated_at_ms, snapshot.accounts.length]);

  // The cards appear first and the program, version and Store probes finish
  // behind them. While a probe is still running the pane asks again, so the
  // answers land on their own and nothing waits for the host.
  useEffect(() => {
    if (!cards.some((card) => card.refresh === "running")) {
      polls.current = 0;
      return;
    }
    if (polls.current >= 40) return;
    polls.current += 1;
    const timer = setTimeout(() => {
      void api.listClientCards().then(setCards).catch(() => undefined);
    }, 600);
    return () => clearTimeout(timer);
  }, [cards]);

  const visible = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return cards.filter((card) => {
      if (!needle) return true;
      return card.label.toLowerCase().includes(needle) || card.id.includes(needle) || card.vendor.includes(needle);
    });
  }, [cards, query]);

  const current = cards.find((card) => card.id === selected);
  if (current) {
    return (
      <ClientDetail
        card={current}
        snapshot={snapshot}
        hookConfig={current.id === current.agent ? hookConfigs.find((hook) => hook.agent === current.agent) : undefined}
        onBack={() => setSelected(null)}
        onRefreshDiagnostics={onRefreshDiagnostics}
        onToast={onToast}
        onPatch={async (id, patch) => {
          const next = await api.setClientPreference(id, patch);
          setCards((prev) => prev.map((card) => (card.id === next.id ? next : card)));
        }}
        onRefresh={async (id) => {
          const next = await api.refreshClient(id);
          setCards((prev) => prev.map((card) => (card.id === next.id ? next : card)));
          onToast(t("clients.refresh_ok"));
        }}
      />
    );
  }

  const active = visible.filter((card) => !card.legacy);
  const legacy = visible.filter((card) => card.legacy);
  const groups = groupCards(active);

  return (
    <div className="space-y-5">
      <SettingsSection title={pickText(resolvedLang, { zh: "智能体消息传递", en: "Agent messaging", ja: "エージェント間メッセージ" })}>
        <div className="p-3.5"><MessagingSettings onNotice={onToast} /></div>
      </SettingsSection>
      <div className="relative">
        <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2" style={{ color: "var(--hud-text-muted)" }} />
        <input
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder={t("clients.search")}
          className="w-full rounded-lg border py-2 pl-8 pr-3 text-[13px]"
          style={{ borderColor: "var(--hud-border)", background: "var(--hud-card)", color: "var(--hud-text)" }}
        />
      </div>
      {error && <div className="text-[12px]" style={{ color: "var(--hud-danger, #e11d48)" }}>{error}</div>}
      <SettingsSection title={t("settings.sidebar_agents")}>
        {groups.map((group) => (
          <div key={group.vendor}>
            <div className="px-3.5 pt-2 text-[11px] font-medium" style={{ color: "var(--hud-text-muted)" }}>
              {vendorLabel(group.vendor, resolvedLang)}
              {group.merged && <span className="ml-2"><SettingsStatusPill tone="neutral">{t("clients.merged")}</SettingsStatusPill></span>}
            </div>
            {group.rows.map((card) => (
              <button key={card.id} type="button" onClick={() => setSelected(card.id)} className="flex w-full min-h-[40px] items-center gap-2 px-3.5 py-2 text-left text-[13px] cursor-pointer" style={{ color: "var(--hud-text)" }}>
                <AgentIcon agent={card.agent} size={18} />
                <span className="min-w-0 flex-1 truncate">{card.label}</span>
                <SettingsStatusPill tone="neutral">{t(`clients.presence_${card.presence}`)}</SettingsStatusPill>
                {!card.enabled && <SettingsStatusPill tone="amber">{t("clients.state_off")}</SettingsStatusPill>}
                <ChevronRight className="h-3.5 w-3.5" />
              </button>
            ))}
          </div>
        ))}
      </SettingsSection>
      {legacy.length > 0 && (
        <CollapsibleCard title={t("clients.legacy")} defaultOpen={false}>
          {legacy.map((card) => (
            <button key={card.id} type="button" onClick={() => setSelected(card.id)} className="flex w-full items-center gap-2 px-3.5 py-2 text-left text-[13px] cursor-pointer" style={{ color: "var(--hud-text)" }}>
              <AgentIcon agent={card.agent} size={18} />
              <span className="flex-1 truncate">{card.label}</span>
              <ChevronRight className="h-3.5 w-3.5" />
            </button>
          ))}
        </CollapsibleCard>
      )}
    </div>
  );
}

function groupCards(cards: ClientCard[]) {
  const order: string[] = [];
  const map = new Map<string, ClientCard[]>();
  for (const card of [...cards].sort((a, b) => a.rank - b.rank)) {
    const rows = map.get(card.vendor) ?? [];
    if (rows.length === 0) order.push(card.vendor);
    rows.push(card);
    map.set(card.vendor, rows);
  }
  return order.map((vendor) => {
    const rows = map.get(vendor) ?? [];
    return { vendor, rows, merged: rows.some((card) => card.merged) };
  });
}
