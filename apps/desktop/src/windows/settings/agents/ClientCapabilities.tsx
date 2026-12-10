import { useMemo } from "react";
import { useI18n } from "../../../i18n";
import { SettingsRow, SettingsSection, SettingsStatusPill } from "../settingsShared";
import { capabilityRows, type CapabilityInput } from "./capabilityMatrix";
import { useWord } from "./clientWords";
import type { CapabilityKind, CapabilityRow, ClientCard } from "./clientModel";

const KINDS: CapabilityKind[] = ["supported", "needs_config", "elsewhere", "unsupported"];

const TONE: Record<CapabilityKind, "green" | "blue" | "amber" | "neutral"> = {
  supported: "green",
  needs_config: "blue",
  elsewhere: "amber",
  unsupported: "neutral",
};

/** One item, with the reason the backend gave and the evidence it stands on. */
function Item({ row, word }: { row: CapabilityRow; word: (prefix: string, word?: string | null) => string | undefined }) {
  const { t } = useI18n();
  const subtitle = row.withheld ? t("clients.tools_no_connection_hint") : word("clients.reason_", row.reason);
  return (
    <SettingsRow
      title={t(`clients.capability_item_${row.id}`)}
      subtitle={subtitle}
      below={
        row.evidence.length > 0 ? (
          <details className="pt-0.5">
            <summary className="text-[11px] cursor-pointer" style={{ color: "var(--hud-text-muted)" }}>
              {t("clients.finding_evidence")}
            </summary>
            <div className="pt-1 space-y-0.5">
              {row.evidence.map((line) => (
                <div key={line} className="truncate text-[11px]" style={{ color: "var(--hud-text-muted)" }} title={line}>
                  {line}
                </div>
              ))}
            </div>
          </details>
        ) : undefined
      }
    >
      <SettingsStatusPill tone={TONE[row.kind]}>{t(`clients.capability_${row.kind}`)}</SettingsStatusPill>
    </SettingsRow>
  );
}

/** What this client can do, in one place: the switches, the two components
 * Agent HUD puts into it and the operations on its sessions, each sorted
 * into what works now, what needs configuring, what something else does and
 * what nothing does. Every row is a backend answer; nothing is inferred. */
export function ClientCapabilities({ card, input }: { card: ClientCard; input: CapabilityInput }) {
  const { t } = useI18n();
  const word = useWord();
  const rows = useMemo(() => capabilityRows(card, input), [card, input]);
  return (
    <SettingsSection title={t("clients.capabilities_title")} description={t("clients.capabilities_hint")}>
      {KINDS.map((kind) => {
        const mine = rows.filter((row) => row.kind === kind);
        if (mine.length === 0) return null;
        return (
          <div key={kind}>
            <div className="px-3.5 pt-2.5 text-[11px] font-medium" style={{ color: "var(--hud-text-muted)" }}>
              {t(`clients.capability_${kind}`)}
            </div>
            {mine.map((row) => (
              <Item key={row.id} row={row} word={word} />
            ))}
          </div>
        );
      })}
    </SettingsSection>
  );
}
