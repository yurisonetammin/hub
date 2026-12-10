import { useState } from "react";
import { FolderSearch, RefreshCw } from "lucide-react";
import { agentTools } from "../../../agentToolsApi";
import { useI18n } from "../../../i18n";
import { useWord } from "./clientWords";
import type { ClientCard, ClientFinding, ClientInstallation } from "./clientModel";
import { SettingsRow, SettingsSection, SettingsStatusPill } from "../settingsShared";

/** One answered question: its own state, its own reason, its own evidence. */
function FindingRow({ finding, word }: { finding: ClientFinding; word: (prefix: string, word?: string | null) => string | undefined }) {
  const { t } = useI18n();
  const tone = finding.state === "yes" ? "green" : finding.state === "no" ? "neutral" : "amber";
  return (
    <SettingsRow
      title={t(`clients.finding_${finding.item}`)}
      subtitle={finding.reason ? word("clients.reason_", finding.reason) : undefined}
      below={
        finding.evidence.length > 0 ? (
          <details className="pt-0.5">
            <summary className="text-[11px] cursor-pointer" style={{ color: "var(--hud-text-muted)" }}>{t("clients.finding_evidence")}</summary>
            <div className="pt-1 space-y-0.5">
              {finding.evidence.map((row) => (
                <div key={row} className="truncate text-[11px]" style={{ color: "var(--hud-text-muted)" }} title={row}>{row}</div>
              ))}
            </div>
          </details>
        ) : undefined
      }
    >
      <SettingsStatusPill tone={tone}>{t(`clients.finding_${finding.state}`)}</SettingsStatusPill>
    </SettingsRow>
  );
}

export function ClientInstallSection({ card, onToast }: { card: ClientCard; onToast: (msg: string) => void }) {
  const { t } = useI18n();
  const word = useWord();
  const [install, setInstall] = useState<ClientInstallation>(card.install);
  const [pathInput, setPathInput] = useState(card.install.custom_path ?? "");
  const [busy, setBusy] = useState(false);

  const apply = async (run: () => Promise<ClientInstallation>) => {
    setBusy(true);
    try {
      setInstall(await run());
    } catch (err) {
      onToast(String(err));
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    const raw = pathInput.trim();
    await apply(() => agentTools.setClientProgramPath(card.id, raw || null));
  };
  const clear = async () => {
    setPathInput("");
    await apply(() => agentTools.setClientProgramPath(card.id, null));
  };

  const tone = install.presence === "open" ? "green" : install.installed ? "amber" : "neutral";
  const caps = card.capabilities.map((cap) => (
    <span
      key={cap.op}
      className="mr-1.5 text-[11px]"
      style={{ color: cap.supported ? "var(--hud-text)" : "var(--hud-text-muted)", opacity: cap.supported ? 1 : 0.6 }}
    >
      {t(`clients.cap_${cap.op}`)}
      {cap.reason && <span className="ml-0.5" style={{ color: "var(--hud-text-muted)" }}>({word("clients.reason_", cap.reason)})</span>}
    </span>
  ));
  const findings = card.findings.length > 0 ? card.findings : install.findings;
  const probing = card.refresh === "running";

  return (
    <SettingsSection
      title={t("clients.install_section")}
      description={t("clients.install_hint")}
      action={
        <button
          type="button"
          disabled={busy}
          onClick={() => void apply(() => agentTools.refreshClientInstallation(card.id))}
          className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] cursor-pointer disabled:opacity-50"
          style={{ borderColor: "var(--hud-border)", color: "var(--hud-text)" }}
        >
          <RefreshCw className={`h-3 w-3 ${busy ? "animate-spin" : ""}`} />
          {t("clients.install_refresh")}
        </button>
      }
    >
      {probing && (
        <SettingsRow title={t("clients.cards_probing")} subtitle={undefined}>
          <RefreshCw className="h-3.5 w-3.5 animate-spin" style={{ color: "var(--hud-text-muted)" }} />
        </SettingsRow>
      )}
      <SettingsRow
        title={t("clients.install_state")}
        tag={word("clients.kind_", install.kind)}
        subtitle={install.unusable_reason ? word("clients.reason_", install.unusable_reason) : undefined}
      >
        <SettingsStatusPill tone={tone}>{t(`clients.presence_${install.presence}`)}</SettingsStatusPill>
      </SettingsRow>
      <SettingsRow title={t("clients.install_connected")} subtitle={undefined}>
        <SettingsStatusPill tone={card.connected ? "green" : "neutral"}>
          {t(card.connected ? "clients.connected_yes" : "clients.connected_no")}
        </SettingsStatusPill>
      </SettingsRow>
      <SettingsRow title={t("clients.install_selected")} subtitle={install.selected ?? t("clients.install_none")}>
        {install.selected && (
          <span className="text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
            {word("clients.source_", install.selected_source)}
            {install.selected_reason === "custom_path" ? ` · ${t("clients.select_custom_path")}` : ""}
          </span>
        )}
      </SettingsRow>
      {/* Opening the client and starting a session in it are two answers: a
        * desktop application can be opened and still have no session Agent
        * HUD can drive. */}
      <SettingsRow
        title={t("clients.finding_open")}
        subtitle={install.open_program ?? word("clients.reason_", install.open_reason) ?? t("clients.install_none")}
      />
      <SettingsRow
        title={t("clients.finding_start")}
        subtitle={install.start_program ?? word("clients.reason_", install.start_reason) ?? t("clients.install_none")}
      />
      <SettingsRow
        title={t("clients.install_version")}
        subtitle={install.version ?? undefined}
        muted={!install.version}
      >
        {!install.version && <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>{t("clients.version_unknown")}</span>}
      </SettingsRow>
      {install.custom_path && (
        <SettingsRow
          title={t("clients.install_custom_set")}
          subtitle={install.custom_problem ? word("clients.reason_", install.custom_problem) : undefined}
        />
      )}
      <SettingsRow title={t("clients.install_caps")} subtitle={undefined} below={<div className="pt-0.5">{caps}</div>} />
      {findings.map((finding) => (
        <FindingRow key={finding.item} finding={finding} word={word} />
      ))}

      <SettingsRow title={t("clients.install_candidates")} subtitle={undefined}>
        <FolderSearch className="h-3.5 w-3.5" style={{ color: "var(--hud-text-muted)" }} />
      </SettingsRow>
      <div className="px-3.5 pb-2.5 space-y-1">
        {install.candidates.length === 0 && (
          <div className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>{t("clients.install_no_candidates")}</div>
        )}
        {install.candidates.map((candidate) => (
          <div key={`${candidate.path}`} className="flex items-center gap-2 min-w-0">
            <span
              className="inline-block h-1.5 w-1.5 shrink-0 rounded-full"
              style={{ backgroundColor: candidate.usable ? "var(--hud-mint)" : "var(--hud-text-muted)" }}
            />
            <span className="truncate text-[11.5px]" style={{ color: candidate.usable ? "var(--hud-text)" : "var(--hud-text-muted)" }} title={candidate.path}>
              {candidate.path}
            </span>
            <span className="shrink-0 text-[10.5px]" style={{ color: "var(--hud-text-muted)" }}>
              {word("clients.source_", candidate.source)}
              {candidate.reason ? ` · ${word("clients.reason_", candidate.reason)}` : ""}
            </span>
          </div>
        ))}
        {install.probed.length > 0 && (
          <details className="pt-1">
            <summary className="text-[11px] cursor-pointer" style={{ color: "var(--hud-text-muted)" }}>{t("clients.install_probed")}</summary>
            <div className="pt-1 space-y-0.5">
              {install.probed.map((place) => (
                <div key={place} className="truncate text-[11px]" style={{ color: "var(--hud-text-muted)" }} title={place}>{place}</div>
              ))}
            </div>
          </details>
        )}
      </div>

      <div className="px-3.5 py-2.5 space-y-1.5" style={{ borderTop: "1px solid var(--hud-border-subtle)" }}>
        <div className="text-[12px]" style={{ color: "var(--hud-text)" }}>{t("clients.install_custom_label")}</div>
        <div className="flex items-center gap-2">
          <input
            value={pathInput}
            onChange={(event) => setPathInput(event.target.value)}
            placeholder={t("clients.install_custom_placeholder")}
            spellCheck={false}
            className="flex-1 min-w-0 rounded-md border px-2 py-1 text-[12px] bg-transparent"
            style={{ borderColor: "var(--hud-border)", color: "var(--hud-text)" }}
          />
          <button
            type="button"
            disabled={busy || !pathInput.trim()}
            onClick={() => void save()}
            className="rounded-md border px-2 py-1 text-[11px] cursor-pointer disabled:opacity-50"
            style={{ borderColor: "var(--hud-border)", color: "var(--hud-text)" }}
          >
            {t("clients.install_custom_save")}
          </button>
          <button
            type="button"
            disabled={busy || !install.custom_path}
            onClick={() => void clear()}
            className="rounded-md border px-2 py-1 text-[11px] cursor-pointer disabled:opacity-50"
            style={{ borderColor: "var(--hud-border)", color: "var(--hud-text)" }}
          >
            {t("clients.install_custom_clear")}
          </button>
        </div>
        <div className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>{t("clients.install_custom_hint")}</div>
      </div>
    </SettingsSection>
  );
}
