import { RelaySettingsSection } from "../../components/RelaySettingsSection";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import { SettingsSection } from "./settingsShared";

interface Props {
  snapshot: HudSnapshotEx;
  onToast: (msg: string) => void;
}

export function RelaysPane({ snapshot, onToast }: Props) {
  const { t } = useI18n();
  return (
    <div className="space-y-6">
      <SettingsSection
        title={t("settings.relays_card_title")}
        description={t("settings.relays_card_desc")}
      >
        <div className="p-3.5">
          <RelaySettingsSection
            relays={snapshot.account_analytics?.relays ?? []}
            settings={snapshot.config.relay_settings ?? {}}
            accounts={snapshot.accounts}
            onToast={onToast}
          />
        </div>
      </SettingsSection>
    </div>
  );
}
