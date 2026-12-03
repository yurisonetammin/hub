import { useEffect, useState } from "react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { HudSnapshotEx } from "../../screenTypes";
import type { HotkeyAction } from "../../types";
import {
  MintSwitch,
  SettingsRow,
  SettingsSection,
  SettingsStatusPill,
  formatKeyEventToShortcut,
  pickText,
} from "./settingsShared";

interface Props {
  snapshot: HudSnapshotEx;
  onToast: (msg: string) => void;
}

export function HotkeysSection({ snapshot, onToast }: Props) {
  const { t, resolvedLang } = useI18n();
  const cfg = snapshot.config;

  const [hkToggle, setHkToggle] = useState(cfg.hotkey_toggle_drawer);
  const [hkApprove, setHkApprove] = useState(cfg.hotkey_approve_top);
  const [hkDeny, setHkDeny] = useState(cfg.hotkey_deny_top);
  const [hkDock, setHkDock] = useState(cfg.hotkey_toggle_dock);

  useEffect(() => {
    setHkToggle(cfg.hotkey_toggle_drawer);
    setHkApprove(cfg.hotkey_approve_top);
    setHkDeny(cfg.hotkey_deny_top);
    setHkDock(cfg.hotkey_toggle_dock);
  }, [
    cfg.hotkey_toggle_drawer,
    cfg.hotkey_approve_top,
    cfg.hotkey_deny_top,
    cfg.hotkey_toggle_dock,
  ]);

  const handleSave = async () => {
    const snap = await api.updateHotkeys({
      hotkey_toggle_drawer: hkToggle,
      hotkey_approve_top: hkApprove,
      hotkey_deny_top: hkDeny,
      hotkey_toggle_dock: hkDock,
    });
    const failed = snap.hotkeys.filter(
      (h) => snap.config.hotkeys_enabled && !h.registered,
    );
    onToast(
      failed.length > 0
        ? `${t("rules.hk_conflict")}: ${failed[0].shortcut}`
        : t("rules.hk_registered"),
    );
  };

  const hotkeyStatusFor = (action: HotkeyAction) =>
    snapshot.hotkeys.find((h) => h.action === action);

  return (
    <SettingsSection
      title={t("rules.hotkeys_title")}
      description={t("settings.hotkeys_desc")}
      action={
        <MintSwitch
          checked={cfg.hotkeys_enabled}
          ariaLabel={t("rules.hotkeys_title")}
          onChange={(next) => void api.updateHotkeys({ hotkeys_enabled: next })}
        />
      }
    >
      {(
        [
          ["toggle_drawer", t("rules.hk_toggle_drawer"), hkToggle, setHkToggle],
          ["approve_top", t("rules.hk_approve_top"), hkApprove, setHkApprove],
          ["deny_top", t("rules.hk_deny_top"), hkDeny, setHkDeny],
          ["toggle_dock", t("rules.hk_toggle_dock"), hkDock, setHkDock],
        ] as [HotkeyAction, string, string, (v: string) => void][]
      ).map(([action, label, value, setter]) => {
        const st = hotkeyStatusFor(action);
        return (
          <SettingsRow key={action} title={label}>
            <input
              type="text"
              value={value}
              onChange={(e) => setter(e.target.value)}
              onKeyDown={(e) => {
                const formatted = formatKeyEventToShortcut(e);
                if (formatted) {
                  e.preventDefault();
                  setter(formatted);
                }
              }}
              placeholder={t("rules.hk_placeholder")}
              className="w-36 rounded-md border px-2 py-1 font-mono text-[11px] outline-none"
              style={{
                backgroundColor: "var(--hud-surface-muted)",
                borderColor: "var(--hud-border)",
                color: "var(--hud-text)",
              }}
            />
            {cfg.hotkeys_enabled && st && (
              <SettingsStatusPill tone={st.registered ? "green" : "red"}>
                {t(st.registered ? "rules.hk_registered" : "rules.hk_conflict")}
              </SettingsStatusPill>
            )}
          </SettingsRow>
        );
      })}
      <div className="flex items-center justify-between px-3.5 py-2.5">
        <span className="text-[11px]" style={{ color: "var(--hud-text-muted)" }}>
          {pickText(resolvedLang, {
            zh: "点击输入框并按下组合键，然后应用。",
            en: "Focus a field and press a key combo, then apply.",
            ja: "入力欄でキーの組み合わせを押して適用します。",
          })}
        </span>
        <button
          type="button"
          onClick={() => void handleSave()}
          className="rounded-md px-3 py-1 text-[11.5px] font-medium text-white cursor-pointer"
          style={{ backgroundColor: "var(--hud-accent)" }}
        >
          {t("rules.hk_save")}
        </button>
      </div>
    </SettingsSection>
  );
}
