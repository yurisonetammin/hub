import { useRef } from "react";
import type { ApprovalCard } from "./chat/InteractionCard";

export interface WorkspaceEvent {
  type: "chat_delta" | "chat_item" | "chat_state" | "room_changed" | "task_updated" | "media_updated" | "attention_changed";
  seq: number;
  chat?: string;
  key?: string;
  delta?: string;
  role?: string;
  kind?: string;
  item?: { id?: number; key?: string; role?: string; text?: string; kind?: string };
  status?: string;
  detail?: string | null;
  approval?: ApprovalCard | null;
  room?: string;
  task?: string;
  result?: string | null;
  job?: string;
  state?: string;
}

export interface ChatMessage {
  id: number;
  key?: string;
  role: string;
  text: string;
  kind?: string;
}

interface ConversationPatch {
  id: string;
  status: string;
  detail?: string;
  approval?: ApprovalCard;
  messages: ChatMessage[];
}

export function applyConversation<T extends ConversationPatch>(chat: T, event: WorkspaceEvent): T {
  if (event.chat !== chat.id) return chat;
  if (event.type === "chat_delta" && event.key && typeof event.delta === "string") {
    const messages = chat.messages.slice();
    const index = messages.findIndex(message => message.key === event.key);
    if (index >= 0) {
      const current = messages[index];
      messages[index] = { ...current, text: current.text + event.delta, role: event.role ?? current.role, kind: event.kind ?? current.kind };
    } else {
      const id = messages.reduce((max, message) => Math.max(max, message.id), 0) + 1;
      messages.push({ id, key: event.key, role: event.role || "assistant", text: event.delta, kind: event.kind });
    }
    return { ...chat, messages };
  }
  if (event.type === "chat_item" && event.item) {
    const item = event.item;
    const messages = chat.messages.slice();
    const index = messages.findIndex(message => (item.key && message.key === item.key) || (item.id != null && message.id === item.id));
    const next: ChatMessage = {
      id: item.id ?? (index >= 0 ? messages[index].id : messages.reduce((max, message) => Math.max(max, message.id), 0) + 1),
      key: item.key ?? (index >= 0 ? messages[index].key : undefined),
      role: item.role ?? (index >= 0 ? messages[index].role : "assistant"),
      text: item.text ?? "",
      kind: item.kind ?? (index >= 0 ? messages[index].kind : undefined),
    };
    if (index >= 0) messages[index] = next;
    else messages.push(next);
    return { ...chat, messages };
  }
  if (event.type === "chat_state" && event.status) {
    return {
      ...chat,
      status: event.status,
      detail: event.detail ?? undefined,
      approval: event.approval ?? undefined,
    };
  }
  return chat;
}

interface FeedPatch {
  id: string;
  status?: string;
  detail?: string;
  result?: string;
}

export function applyFeed<T extends FeedPatch>(items: T[], event: WorkspaceEvent): { items: T[]; missing: boolean } {
  if (event.type !== "task_updated" || !event.task) return { items, missing: false };
  const index = items.findIndex(item => item.id === event.task);
  if (index < 0) return { items, missing: true };
  const next = items.slice();
  const current = next[index];
  next[index] = {
    ...current,
    status: event.status ?? current.status,
    detail: event.detail === undefined ? current.detail : event.detail ?? undefined,
    result: event.result === undefined ? current.result : event.result ?? undefined,
  };
  return { items: next, missing: false };
}

interface MediaPatch {
  id: string;
  state: string;
  detail?: string;
}

export function applyWorkspace<T extends { items: FeedPatch[] }>(data: T, event: WorkspaceEvent): T | "refresh" | null {
  if (event.type === "task_updated") {
    const patched = applyFeed(data.items, event);
    return patched.missing ? "refresh" : { ...data, items: patched.items };
  }
  if (event.type === "room_changed" || event.type === "attention_changed") return "refresh";
  return null;
}

export function applyMedia<T extends MediaPatch>(jobs: T[], event: WorkspaceEvent): { jobs: T[]; missing: boolean } {
  if (event.type !== "media_updated" || !event.job) return { jobs, missing: false };
  const index = jobs.findIndex(job => job.id === event.job);
  if (index < 0) return { jobs, missing: true };
  const next = jobs.slice();
  const current = next[index];
  next[index] = {
    ...current,
    state: event.state ?? current.state,
    detail: event.detail === undefined ? current.detail : event.detail ?? undefined,
  };
  return { jobs: next, missing: false };
}

/** Snapshot seq is the high-water mark. Older incremental events are ignored. */
export function useEventCursor() {
  const seq = useRef(0);
  const ready = useRef(false);
  const pending = useRef<WorkspaceEvent[]>([]);
  const deliver = (event: WorkspaceEvent, apply: (event: WorkspaceEvent) => void) => {
    if (ready.current && event.seq <= seq.current) return;
    if (!ready.current) {
      pending.current.push(event);
      return;
    }
    seq.current = event.seq;
    apply(event);
  };
  const noteSnapshot = (eventSeq: number | undefined, applySnapshot: () => void, applyEvent: (event: WorkspaceEvent) => void) => {
    if (eventSeq == null) {
      applySnapshot();
      return;
    }
    if (ready.current && eventSeq < seq.current) return;
    seq.current = Math.max(seq.current, eventSeq);
    applySnapshot();
    ready.current = true;
    const queued = pending.current.splice(0);
    for (const event of queued) {
      if (event.seq <= seq.current) continue;
      seq.current = event.seq;
      applyEvent(event);
    }
  };
  return { deliver, noteSnapshot };
}
