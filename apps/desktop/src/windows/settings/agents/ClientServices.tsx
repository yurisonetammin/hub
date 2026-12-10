import { useI18n } from "../../../i18n";
import { SettingsRow, SettingsSection, SettingsStatusPill } from "../settingsShared";
import { DiagnosticEvidence } from "./DiagnosticEvidence";
import { toolState, TOOL_ACTIONS, type DiagCapability } from "./clientModel";
import type { ClientDiagnostics } from "./clientDiagnostics";

/** One diagnosed capability: what it is, why, the actions that repair it and
 * the evidence it was decided from. */
function Capability({
  title,
  capability,
  busy,
  actions,
  onAction,
}: {
  title: string;
  capability: DiagCapability | null;
  busy: boolean;
  actions: string[];
  onAction: (action: string) => void;
}) {
  const { t } = useI18n();
  if (!capability) {
    return <SettingsRow title={title} subtitle={t("clients.state_unverified")} />;
  }
  const state = toolState(capability.state);
  const reason = state.reason ? capability.reason : t("clients.tools_no_connection_hint");
  return (
    <SettingsRow
      title={title}
      subtitle={reason ?? undefined}
      below={<DiagnosticEvidence capability={capability} />}
    >
      <SettingsStatusPill tone={state.tone}>{t(state.key)}</SettingsStatusPill>
      {actions.map((action) => (
        <button
          key={action}
          type="button"
          disabled={busy}
          onClick={() => onAction(action)}
          className="rounded-md border px-2 py-1 text-[11px] cursor-pointer disabled:opacity-50"
          style={{ borderColor: "var(--hud-border)", color: "var(--hud-text)" }}
        >
          {t(TOOL_ACTIONS[action] ?? `clients.tools_action_${action}`)}
        </button>
      ))}
    </SettingsRow>
  );
}

/** The repairs for what Agent HUD put into this client. The capability
 * matrix beside it says what each component can do; this panel is where the
 * backend's own actions are run. */
export function ClientServices({ diagnostics }: { diagnostics: ClientDiagnostics }) {
  const { t } = useI18n();
  const { service, mcpId, mcp, readFailed, busy, reload, run } = diagnostics;

  // The backend names the repairs for each state; removing what is installed
  // stays available whatever the state says, as it always was.
  const toolActions = mcp
    ? [...new Set([...mcp.tools.actions, ...(mcp.installed && !mcp.tools.actions.includes("remove") ? ["remove"] : [])])]
    : [];
  const channelActions = mcp && mcpId === "claude"
    ? [...new Set([...mcp.messages.actions.filter((action) => action === "prepare")])]
    : [];

  return (
    <SettingsSection
      title={t("tools.title")}
      action={
        <button
          type="button"
          disabled={busy}
          onClick={() => void reload()}
          className="rounded-md border px-2 py-1 text-[11px] cursor-pointer disabled:opacity-50"
          style={{ borderColor: "var(--hud-border)", color: "var(--hud-text)" }}
        >
          {t("clients.install_refresh")}
        </button>
      }
    >
      <SettingsRow title={t("clients.feature_messages")} subtitle={service?.atStop ? t("clients.messages_at_stop") : undefined}>
        {t("clients.state_" + (service?.messages ?? "unverified"))}
      </SettingsRow>
      {readFailed ? (
        <SettingsRow title={t("clients.feature_tools")} subtitle={t("clients.state_read_failed")} />
      ) : !mcpId ? (
        <SettingsRow title={t("clients.feature_tools")} subtitle={t("tools.mcp_no_setup")} />
      ) : (
        <Capability
          title={t("clients.feature_tools")}
          capability={mcp?.tools ?? null}
          busy={busy}
          actions={toolActions}
          onAction={(action) => void run(action)}
        />
      )}
      {mcp && (
        <Capability
          title={t("clients.channel_title")}
          capability={mcp.messages}
          busy={busy}
          actions={channelActions}
          onAction={(action) => void run(action)}
        />
      )}
    </SettingsSection>
  );
}
