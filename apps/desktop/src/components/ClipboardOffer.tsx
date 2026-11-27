import { useEffect, useState } from "react";
import { Clipboard } from "lucide-react";
import { agentTools } from "../agentToolsApi";
import { useI18n } from "../i18n";

export function ClipboardOffer() {
  const {t} = useI18n();
  const [available, setAvailable] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    const subscription = agentTools.onClipboardOffer((offer) => {
      if (active) {
        setError("");
        setAvailable(offer);
      }
    });
    void subscription.then(() => agentTools.clipboardOffer()).then((offer) => {
      if (active) setAvailable(offer);
    }).catch(() => {});
    return () => {
      active = false;
      void subscription.then((off) => off()).catch(() => {});
    };
  }, []);
  if (!available) return null;
  return (
    <button type="button" onClick={() => void agentTools.captureClipboard().catch((err) => setError(String(err)))}
      className="rounded-md bg-sky-950 p-1.5 text-sky-200 hover:bg-sky-900"
      title={error || t("tools.clipboard_capture")} aria-label={t("tools.clipboard_capture")}>
      <Clipboard className="h-3.5 w-3.5" />
    </button>
  );
}
