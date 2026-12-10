import { Fragment, useEffect, useState, type CSSProperties, type ReactNode } from "react";
import type { HudPanelName, HudPanelNode, HudPanelSlot } from "../hudPanelLayout";
import { useI18n } from "../i18n";
import { formatQuantity, quotaUsedPct } from "../quota";
import type { AccountQuotaView, QuotaWindow, SessionView, UsageSummary } from "../types";
import { accountProviderLabel, getAgentMeta } from "./AgentBadge";
import { useHudLayout, useHudRedaction } from "./HudDesign";

type Slots = Partial<Record<HudPanelSlot, ReactNode>>;
interface PanelData {
  sessions: SessionView[];
  accounts: AccountQuotaView[];
  usage: UsageSummary;
}

interface Props extends PanelData {
  panel: HudPanelName;
  slots: Slots;
}

interface NodeProps {
  node: HudPanelNode;
  slots: Slots;
  data: PanelData;
  item?: CollectionItem;
}

type CollectionItem =
  | { key: string; kind: "session"; session: SessionView }
  | { key: string; kind: "window"; account: AccountQuotaView; window: QuotaWindow; used: number }
  | { key: string; kind: "balance"; account: AccountQuotaView; balance: number };

const accent = "var(--hud-custom-accent, #7dd3fc)";

export function HudPanel({ panel, slots, ...data }: Props) {
  const design = useHudLayout().panels?.[panel];
  if (!design) {
    return <>{Object.entries(slots).map(([key, content]) => <Fragment key={key}>{content}</Fragment>)}</>;
  }
  return <PanelNode node={design} slots={slots} data={data} />;
}

function styleFor(node: HudPanelNode): CSSProperties {
  const style = node.style;
  return {
    color: style?.color ?? undefined,
    backgroundColor: style?.background ?? undefined,
    borderColor: style?.borderColor ?? undefined,
    borderStyle: style?.borderColor ? "solid" : undefined,
    borderWidth: style?.borderColor ? 1 : undefined,
    borderRadius: style?.radius ?? undefined,
    padding: style?.padding ?? undefined,
    width: style?.width ?? undefined,
    maxWidth: style?.width ? "100%" : undefined,
    flexGrow: style?.width ? 0 : undefined,
    fontSize: style?.fontSize ?? undefined,
    fontWeight: style?.bold ? 700 : undefined,
    gridColumn: style?.colSpan ? `span ${style.colSpan}` : undefined,
    gridRow: style?.rowSpan ? `span ${style.rowSpan}` : undefined,
  };
}

function PanelNode({ node, slots, data, item }: NodeProps) {
  const redact = useHudRedaction();
  const style = styleFor(node);
  const container = node.type === "row" || node.type === "column" || node.type === "grid";
  const label = node.label && (redact ? "••••••" : node.label);

  if (node.type === "repeat") {
    return (
      <section className="min-w-0" style={style}>
        {label && <p className="mb-1 break-words">{label}</p>}
        <div className="grid" style={{ gap: node.style?.gap ?? 8 }}>
          {collectionItems(node, data).map((item) => (
            <div className="grid min-w-0" key={item.key} style={{ gap: node.style?.gap ?? 8 }}>
              {node.children?.map((child) => (
                <PanelNode key={child.id} node={child} slots={slots} data={data} item={item} />
              ))}
            </div>
          ))}
        </div>
      </section>
    );
  }

  if (container) {
    return (
      <section className="min-w-0" style={style}>
        {label && <p className="mb-1 break-words">{label}</p>}
        <div
          className={node.type === "grid" ? "grid" : node.type === "row" ? "flex flex-wrap" : "flex flex-col"}
          style={{
            gap: node.style?.gap ?? 8,
            alignItems: node.style?.align ?? "stretch",
            gridTemplateColumns: node.type === "grid"
              ? `repeat(${node.columns ?? 1}, minmax(0, 1fr))` : undefined,
          }}
        >
          {node.children?.map((child) => (
            <PanelNode key={child.id} node={child} slots={slots} data={data} item={item} />
          ))}
        </div>
      </section>
    );
  }

  if (node.type === "divider") {
    return <hr className="w-full border-0 border-t border-slate-700" aria-label={label} style={style} />;
  }
  return (
    <div className={`min-w-0 grow break-words ${node.type === "slot" ? "" : "text-xs"}`} style={style}>
      {label && <p className="mb-1 text-[0.9em] opacity-85">{label}</p>}
      <NodeContent node={node} slots={slots} data={data} item={item} />
    </div>
  );
}

function NodeContent({ node, slots, data, item }: NodeProps) {
  const redact = useHudRedaction();
  const { t } = useI18n();
  switch (node.type) {
    case "slot":
      return node.slot ? slots[node.slot] : null;
    case "text":
      return <p>{redact ? "••••••" : node.text}</p>;
    case "clock":
      return <HudClock />;
    case "field":
      return item && <BoundField item={item} field={node.field} />;
    case "metric": {
      const { measure } = node;
      const { usage, sessions } = data;
      const measures = {
        sessions: sessions.length,
        running: sessions.filter((session) => session.status === "running").length,
        today_tokens: usage.today_tokens,
        today_cost: usage.today_cost_usd,
        total_tokens: usage.last_30d_tokens,
        total_cost: usage.last_30d_cost_usd,
      };
      if (!measure || measure === "daily_cost" || measure === "daily_tokens") return null;
      const value = measures[measure];
      return (
        <span className="tabular-nums">
          {!node.label && <span className="mr-1 opacity-80">{t(`tools.hud_measure_${measure}`)}</span>}
          {measure.endsWith("_cost") ? `$${value.toFixed(2)}` : formatQuantity(value)}
        </span>
      );
    }
    case "quota":
      return <HudQuota node={node} windows={item?.kind === "window" ? [item] : quotaWindows(node, data.accounts)} />;
    case "balance": {
      const account = item?.kind === "balance" ? item.account : data.accounts.find((account) =>
        (!node.agent || account.agent === node.agent) && account.balance != null);
      if (!account || account.balance == null) return <span>—</span>;
      return <span className="tabular-nums">{accountProviderLabel(account.agent, account.provider)} · {formatQuantity(account.balance)} {account.balance_currency}</span>;
    }
    case "chart":
      return <DailyChart usage={data.usage} cost={node.measure === "daily_cost"} />;
    default:
      return null;
  }
}

function HudClock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 1_000);
    return () => window.clearInterval(timer);
  }, []);
  return <time className="tabular-nums">{now.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })}</time>;
}

type WindowItem = Extract<CollectionItem, { kind: "window" }>;

function quotaWindows(node: HudPanelNode, accounts: AccountQuotaView[]): WindowItem[] {
  return accounts
    .filter((account) => account.status === "ok" && (!node.agent || account.agent === node.agent))
    .flatMap((account) => account.windows.flatMap((window) => {
      if (node.window && node.window.toLocaleLowerCase() !== window.label.toLocaleLowerCase()) return [];
      const used = quotaUsedPct(window);
      return used == null ? [] : [{ kind: "window", key: `${account.id}/${window.label}`, account, window, used } satisfies WindowItem];
    }))
    .sort((a, b) => b.used - a.used);
}

function collectionItems(node: HudPanelNode, data: PanelData): CollectionItem[] {
  const limit = node.limit ?? 5;
  if (node.collection === "sessions") {
    return data.sessions.filter((session) => !node.agent || session.agent === node.agent).slice(0, limit)
      .map((session) => ({ kind: "session", key: session.id, session }));
  }
  if (node.collection === "windows") return quotaWindows(node, data.accounts).slice(0, limit);
  return data.accounts.flatMap((account) =>
    (node.agent && account.agent !== node.agent) || account.balance == null
      ? [] : [{ kind: "balance", key: account.id, account, balance: account.balance } satisfies CollectionItem]
  ).slice(0, limit);
}

function BoundField({ item, field }: { item: CollectionItem; field: HudPanelNode["field"] }) {
  const { t } = useI18n();
  const data = item.kind === "session" ? {
    agent: getAgentMeta(item.session.agent).label,
    title: item.session.title,
    status: t(`status.${item.session.status}`),
    model: item.session.model,
  } : item.kind === "window" ? {
    agent: getAgentMeta(item.account.agent).label,
    provider: accountProviderLabel(item.account.agent, item.account.provider),
    window: item.window.label,
    used: `${Math.round(item.used)}%`,
    remaining: `${Math.round(100 - item.used)}%`,
  } : {
    agent: getAgentMeta(item.account.agent).label,
    provider: accountProviderLabel(item.account.agent, item.account.provider),
    balance: formatQuantity(item.balance),
    currency: item.account.balance_currency,
  };
  const value = field ? (data as Partial<Record<NonNullable<HudPanelNode["field"]>, string | null>>)[field] : null;
  return <span className="tabular-nums">{value ?? "—"}</span>;
}

function HudQuota({ node, windows }: { node: HudPanelNode; windows: WindowItem[] }) {
  const { t } = useI18n();
  const match = windows[0];
  if (!match) return <span>—</span>;
  const value = node.remaining ? 100 - match.used : match.used;
  const amount = `${Math.round(value)}%`;
  const quotaLabel = t(node.remaining ? "quota.left_pct" : "quota.used_pct", { pct: Math.round(value) });
  const details = `${accountProviderLabel(match.account.agent, match.account.provider)} · ${match.window.label} · ${quotaLabel}`;
  if (node.variant === "number") {
    return <span className="tabular-nums" title={details}>{amount}</span>;
  }
  const gaugeColor = node.style?.color ?? accent;
  if (node.variant === "ring") {
    return (
      <div className="grid size-14 place-items-center rounded-full" title={details}
        style={{ background: `conic-gradient(${gaugeColor} ${value}%, #334155 0)` }}>
        <span className="grid size-11 place-items-center rounded-full bg-slate-950 text-[10px] tabular-nums">{amount}</span>
      </div>
    );
  }
  return (
    <div title={details} className="space-y-0.5">
      <p className="text-[0.9em] tabular-nums">{details}</p>
      <div className="h-1.5 overflow-hidden rounded-full bg-slate-700" role="progressbar"
        aria-label={details} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(value)}>
        <div className="h-full rounded-full" style={{ width: amount, backgroundColor: gaugeColor }} />
      </div>
    </div>
  );
}

function DailyChart({ usage, cost }: { usage: UsageSummary; cost: boolean }) {
  const { t } = useI18n();
  const daily = usage.daily.slice(-30);
  const field = cost ? "cost_usd" : "total_tokens";
  const max = Math.max(0.001, ...daily.map((entry) => entry[field]));
  if (daily.length === 0) return <span>—</span>;
  return (
    <div className="flex h-12 items-end gap-0.5" role="img" aria-label={t(cost ? "tools.hud_measure_daily_cost" : "tools.hud_measure_daily_tokens")}>
      {daily.map((entry) => <span key={entry.date} className="min-w-0 flex-1 rounded-t"
        title={`${entry.date} · ${cost ? "$" : ""}${formatQuantity(entry[field])}`}
        style={{ backgroundColor: accent, height: `${entry[field] / max * 100}%` }} />)}
    </div>
  );
}
