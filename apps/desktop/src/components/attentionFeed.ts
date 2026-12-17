import { useSyncExternalStore } from "react";
import { api } from "../api";

export interface AttentionItem {
  id: string;
  rev: number;
  source: string;
  phase: string;
  summary: string;
  title: string;
  agent: string;
  kind: string;
  seen: boolean;
  risk?: string | null;
  created_at?: number;
  actions: string[];
  target?: { chat?: string; project?: string; cwd?: string };
}

const listeners = new Set<() => void>();
let items: AttentionItem[] = [];
let timer: number | undefined;
let sequence = 0;
let signature = "";

export async function refreshAttention() {
  const ticket = ++sequence;
  try {
    const next = (await api.attentionSnapshot()).items ?? [];
    if (ticket !== sequence) return;
    const key = JSON.stringify(next.map(({ id, rev, phase, seen }) => [id, rev, phase, seen]));
    if (signature === key) return;
    signature = key;
    items = next;
    listeners.forEach(listener => listener());
  } catch {
    // Preserve the last known receipt if the desktop bridge is temporarily unavailable.
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (timer === undefined) {
    void refreshAttention();
    timer = window.setInterval(refreshAttention, 1000);
  }
  return () => {
    listeners.delete(listener);
    if (!listeners.size) {
      window.clearInterval(timer);
      timer = undefined;
      sequence++;
    }
  };
}

const read = () => items;
export function useAttentionItems() {
  return useSyncExternalStore(subscribe, read);
}

export function isPending(item: AttentionItem) {
  return item.source === "managed" && (item.phase === "open" || item.phase === "external");
}
