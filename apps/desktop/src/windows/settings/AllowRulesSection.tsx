import { useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import {
  SettingsSection,
  SettingsStatusPill,
  SettingsSwitchRow,
} from "./settingsShared";

interface Props {
  snapshot: HudSnapshotEx;
  onToast: (msg: string) => void;
  showSafeToggle?: boolean;
}

export function AllowRulesSection({
  snapshot,
  onToast,
  showSafeToggle = false,
}: Props) {
  const { t } = useI18n();
  const [newRule, setNewRule] = useState("");

  const handleAdd = async () => {
    const trimmed = newRule.trim();
    if (!trimmed) return;
    await api.addGlobalAllowTool(trimmed);
    setNewRule("");
    onToast(`${t("rules.scope_global")}: ${trimmed}`);
  };

  return (
    <SettingsSection
      title={t("rules.allowlist_title", { count: snapshot.rules.length })}
      description={t("settings.allowlist_desc")}
    >
      {showSafeToggle && (
        <SettingsSwitchRow
          label={t("rules.safe_mode")}
          description={t("rules.safe_mode_desc")}
          checked={snapshot.config.auto_approve_safe}
          onChange={(next) =>
            void api.updateHudSettings({ auto_approve_safe: next })
          }
        />
      )}

      <div className="p-3.5 space-y-2.5">
        <div className="flex items-center gap-2">
          <input
            type="text"
            value={newRule}
            onChange={(e) => setNewRule(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void handleAdd();
              }
            }}
            placeholder={t("rules.allowlist_placeholder")}
            className="flex-1 rounded-lg border px-2.5 py-1.5 text-[12px] outline-none"
            style={{
              backgroundColor: "var(--hud-surface-muted)",
              borderColor: "var(--hud-border)",
              color: "var(--hud-text)",
            }}
          />
          <button
            type="button"
            onClick={() => void handleAdd()}
            className="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11.5px] font-medium text-white cursor-pointer"
            style={{ backgroundColor: "var(--hud-accent)" }}
          >
            <Plus className="h-3.5 w-3.5" />
            {t("rules.add")}
          </button>
        </div>

        {snapshot.rules.length === 0 ? (
          <div className="text-[11.5px]" style={{ color: "var(--hud-text-muted)" }}>
            {t("rules.allowlist_empty")}
          </div>
        ) : (
          <div className="space-y-1.5">
            {snapshot.rules.map((rule, idx) => (
              <div
                key={`${rule.scope}-${rule.session_id ?? "g"}-${rule.tool_name}-${idx}`}
                className="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-[11.5px]"
                style={{
                  backgroundColor: "var(--hud-surface-muted)",
                  borderColor: "var(--hud-border-subtle)",
                }}
              >
                <div className="flex items-center gap-2 min-w-0">
                  <SettingsStatusPill
                    tone={rule.scope === "global" ? "blue" : "neutral"}
                  >
                    {t(
                      rule.scope === "global"
                        ? "rules.scope_global"
                        : "rules.scope_session",
                    )}
                  </SettingsStatusPill>
                  <span
                    className="truncate font-mono"
                    style={{ color: "var(--hud-text)" }}
                  >
                    {rule.tool_name}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    if (rule.scope === "global") {
                      void api.removeGlobalAllowTool(rule.tool_name);
                    } else if (rule.session_id) {
                      void api.revokeSessionRule(rule.session_id, rule.tool_name);
                    }
                  }}
                  className="rounded p-1 text-rose-400 hover:bg-rose-500/15 cursor-pointer"
                  title={t("rules.revoke_tip")}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    </SettingsSection>
  );
}
