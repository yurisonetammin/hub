import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { agentTools, type McpClientRow, type MessagingPreferences } from "../../../agentToolsApi";
import {
  mcpClientOf,
  type ClientCard,
  type ClientServiceState,
  type DeliveryPrefs,
  type DeliveryRouteOption,
} from "./clientModel";

type Saved = MessagingPreferences & DeliveryPrefs;
type SetupAction = "install" | "remove" | "turn_on" | "update";

/** Everything the detail page reads about one client beside its card: the
 * host's own message answer, the diagnosed components, and the delivery
 * routes with the choice made for this card. */
export interface ClientDiagnostics {
  service: ClientServiceState | null;
  mcpId: string | null;
  mcp: McpClientRow | null;
  /** The diagnostics read failed, so no component state is known. */
  readFailed: boolean;
  routes: DeliveryRouteOption[];
  /** The route pinned for this card; null is automatic. */
  pinned: string | null;
  busy: boolean;
  reload: () => Promise<void>;
  run: (action: string) => Promise<void>;
  pin: (route: string | null) => Promise<void>;
}

const UNREAD: ClientServiceState = { messages: "read_failed", atStop: false, mcpId: null };

export function useClientDiagnostics(card: ClientCard, onToast: (text: string) => void): ClientDiagnostics {
  const [service, setService] = useState<ClientServiceState | null>(null);
  const [tools, setTools] = useState<McpClientRow[]>([]);
  const [prefs, setPrefs] = useState<Saved | null>(null);
  const [readFailed, setReadFailed] = useState(false);
  const [busy, setBusy] = useState(false);

  const mcpId = mcpClientOf(card.id, service?.mcpId);

  useEffect(() => {
    let active = true;
    setService(null);
    void invoke<ClientServiceState>("client_services", { id: card.id }).then((result) => {
      if (active) setService(result);
    }).catch(() => {
      if (active) setService(UNREAD);
    });
    void agentTools.mcpClients("status").then(({ clients }) => {
      if (active) {
        setTools(clients);
        setReadFailed(false);
      }
    }).catch(() => {
      if (active) setReadFailed(true);
    });
    void agentTools.preferences().then((saved) => {
      if (active) setPrefs(saved as Saved);
    }).catch(() => undefined);
    return () => {
      active = false;
    };
  }, [card.id, card.enabled]);

  const reload = useCallback(async () => {
    setBusy(true);
    try {
      const [next, status, saved] = await Promise.all([
        invoke<ClientServiceState>("client_services", { id: card.id }).catch(() => UNREAD),
        agentTools.mcpClients("status"),
        agentTools.preferences().catch(() => null),
      ]);
      setService(next);
      setTools(status.clients);
      setReadFailed(false);
      if (saved) setPrefs(saved as Saved);
    } catch (err) {
      onToast(String(err));
    } finally {
      setBusy(false);
    }
  }, [card.id, onToast]);

  const run = useCallback(async (action: string) => {
    if (!mcpId || busy) return;
    setBusy(true);
    try {
      if (action === "prepare") {
        await agentTools.prepareClaude();
        setTools((await agentTools.mcpClients("status")).clients);
      } else {
        setTools((await agentTools.mcpClients(action as SetupAction, mcpId)).clients);
      }
    } catch (err) {
      onToast(String(err));
    } finally {
      setBusy(false);
    }
  }, [mcpId, busy, onToast]);

  // The choice is saved in the messaging preferences, one entry per card, so
  // a desktop app and a command line of the same agent keep their own. The
  // file is read again first, so a switch saved meanwhile is not taken away.
  const pin = useCallback(async (route: string | null) => {
    if (busy) return;
    setBusy(true);
    try {
      const fresh = await agentTools.preferences() as Saved;
      const deliveryRoutes = { ...(fresh.deliveryRoutes ?? {}) };
      if (route) deliveryRoutes[card.id] = route;
      else delete deliveryRoutes[card.id];
      setPrefs(await agentTools.updatePreferences({ ...fresh, deliveryRoutes } as Saved) as Saved);
    } catch (err) {
      onToast(String(err));
    } finally {
      setBusy(false);
    }
  }, [busy, card.id, onToast]);

  return {
    service,
    mcpId,
    mcp: tools.find((tool) => tool.id === mcpId) ?? null,
    readFailed,
    routes: prefs?.routeOptions?.[card.id] ?? [],
    pinned: prefs?.deliveryRoutes?.[card.id] ?? null,
    busy,
    reload,
    run,
    pin,
  };
}
