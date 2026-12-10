import { useI18n } from "../../../i18n";
import { SettingsRow, SettingsSection, SettingsStatusPill } from "../settingsShared";
import { useWord } from "./clientWords";
import type { ClientDiagnostics } from "./clientDiagnostics";

/** How messages reach this client: every verified route the backend lists
 * for it, whether each can reach its sessions, and — where there is more
 * than one — the choice between the client's own order and one route alone.
 * A pinned route is used alone, so a route that cannot reach this client is
 * named with the reason rather than quietly replaced by another. */
export function ClientDeliveryRoutes({ diagnostics }: { diagnostics: ClientDiagnostics }) {
  const { t } = useI18n();
  const word = useWord();
  const { routes, pinned, pin, busy } = diagnostics;
  if (routes.length === 0) {
    return (
      <SettingsSection title={t("clients.routes_title")}>
        <SettingsRow title={t("clients.routes_none")} subtitle={t("clients.routes_none_hint")} />
      </SettingsSection>
    );
  }
  const chosen = routes.find((option) => option.route === pinned) ?? null;
  return (
    <SettingsSection title={t("clients.routes_title")} description={t("clients.routes_hint")}>
      {routes.length > 1 && (
        <SettingsRow
          title={t("clients.routes_choice")}
          subtitle={t(pinned ? "clients.routes_pinned_hint" : "clients.routes_auto_hint")}
        >
          <select
            aria-label={t("clients.routes_choice")}
            className="rounded-md border px-2 py-1 text-[12px]"
            style={{ borderColor: "var(--hud-border)", background: "var(--hud-card)", color: "var(--hud-text)" }}
            disabled={busy}
            value={pinned ?? ""}
            onChange={(event) => void pin(event.target.value || null)}
          >
            <option value="">{t("clients.routes_auto")}</option>
            {routes.map((option) => (
              <option key={option.route} value={option.route}>
                {t(`clients.route_${option.route}`)}
              </option>
            ))}
          </select>
        </SettingsRow>
      )}
      {routes.map((option) => (
        <SettingsRow
          key={option.route}
          title={t(`clients.route_${option.route}`)}
          tag={option.steers ? t("clients.routes_steers") : undefined}
          subtitle={option.reaches ? t(`clients.route_hint_${option.route}`) : word("clients.route_", option.reason)}
          muted={!option.reaches}
        >
          {option.reaches && !option.delivers && (
            <SettingsStatusPill tone="amber">{t("clients.routes_steer_only")}</SettingsStatusPill>
          )}
          <SettingsStatusPill tone={option.reaches ? "green" : "amber"}>
            {t(option.reaches ? "clients.routes_reaches" : "clients.routes_refuses")}
          </SettingsStatusPill>
        </SettingsRow>
      ))}
      {chosen && !chosen.reaches && (
        <SettingsRow
          title={t("clients.routes_unreachable")}
          subtitle={word("clients.route_", chosen.reason) ?? t("clients.routes_unreachable_hint")}
        />
      )}
      {chosen && chosen.reaches && !chosen.delivers && (
        <SettingsRow title={t("clients.routes_no_first_message")} subtitle={t("clients.routes_no_first_message_hint")} />
      )}
    </SettingsSection>
  );
}
