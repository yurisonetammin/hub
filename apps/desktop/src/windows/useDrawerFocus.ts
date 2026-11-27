import { useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";

const editable = [
  "textarea:enabled", "select:enabled",
  "input:enabled:not([type=button],[type=submit],[type=reset],[type=checkbox],[type=radio],[type=hidden])",
  "[contenteditable]:not([contenteditable=false])",
].join(",");
const modal = "dialog[open]";

function usesKeyboard(target: Element | null) {
  return Boolean(target?.closest(`${editable}, ${modal}`));
}

export function useDrawerFocus(enabled: boolean) {
  useEffect(() => {
    if (!enabled) return;
    let frame = 0;
    const request = (active: boolean) =>
      void invoke("set_drawer_input_focus", { active }).catch(() => {});

    const press = (event: PointerEvent) => {
      if (!event.isTrusted || event.button !== 0 || !(event.target instanceof Element)) return;
      const target = event.target;
      const labelled = target.closest("label")?.control ?? null;
      if (usesKeyboard(target) || usesKeyboard(labelled) || target.closest("[data-drawer-activate]")) {
        request(true);
      }
    };

    const releaseWhenIdle = () => {
      cancelAnimationFrame(frame);
      if (!document.hasFocus()) return;
      frame = requestAnimationFrame(() => {
        if (document.hasFocus() && !usesKeyboard(document.activeElement) && !document.querySelector(modal)) {
          request(false);
        }
      });
    };

    // Removing a focused React element need not emit focusout in Chromium.
    const observer = new MutationObserver(releaseWhenIdle);
    observer.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["open"] });
    const cancelRelease = () => cancelAnimationFrame(frame);
    document.addEventListener("pointerdown", press, true);
    document.addEventListener("focusout", releaseWhenIdle, true);
    window.addEventListener("blur", cancelRelease);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
      document.removeEventListener("pointerdown", press, true);
      document.removeEventListener("focusout", releaseWhenIdle, true);
      window.removeEventListener("blur", cancelRelease);
    };
  }, [enabled]);
}
