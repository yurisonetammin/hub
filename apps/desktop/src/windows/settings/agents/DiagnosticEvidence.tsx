import { useI18n } from "../../../i18n";
import type { DiagCapability } from "./clientModel";

interface Look {
  config?: string;
  command?: string | null;
  commandExists?: boolean;
  commandCurrent?: boolean;
  version?: string | null;
  shipped?: string;
  sessions?: string[];
}

/** What a diagnosis was decided from: the settings file, the program the
 * entry points at, the plugin version and the sessions that checked in. */
export function DiagnosticEvidence({ capability }: { capability: DiagCapability }) {
  const { t } = useI18n();
  const look = (capability.evidence ?? {}) as Look;
  const lines: string[] = [];
  if (look.config) lines.push(`${t("clients.tools_config_file")}: ${look.config}`);
  if (look.command) lines.push(`${t("clients.tools_command")}: ${look.command}`);
  if (look.command && look.commandExists === false) lines.push(t("clients.tools_command_missing"));
  if (look.command && look.commandCurrent === false) lines.push(t("clients.tools_command_other"));
  if (look.version) lines.push(`${t("clients.tools_version")}: ${look.version}${look.shipped ? ` / ${look.shipped}` : ""}`);
  if (look.sessions && look.sessions.length > 0) lines.push(`${t("clients.tools_sessions")}: ${look.sessions.join(", ")}`);
  if (lines.length === 0) return null;
  return (
    <div className="space-y-0.5 pt-0.5">
      {lines.map((line) => (
        <div key={line} className="truncate text-[10.5px]" style={{ color: "var(--hud-text-muted)" }} title={line}>
          {line}
        </div>
      ))}
    </div>
  );
}
