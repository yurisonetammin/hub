import { ChevronDown, ChevronRight, GitBranch } from "lucide-react";
import { useState } from "react";
import { AgentIcon } from "../../../components/AgentBadge";
import { useI18n } from "../../../i18n";
import { toAgentKind } from "../layout/engineMeta";
import type { SidebarChild } from "../layout/SessionSidebar";
import { MarkdownContent } from "./MarkdownContent";
import { ToolCallCard } from "./ToolCallCard";

export interface StreamMessage { id: number; key?: string; role: string; text: string; kind?: string }

type Block =
  | { kind: "user"; message: StreamMessage }
  | { kind: "assistant"; message: StreamMessage }
  | { kind: "tools"; id: number; items: StreamMessage[] };

function groupMessages(messages: StreamMessage[]): Block[] {
  const blocks: Block[] = [];
  for (const message of messages) {
    if (message.role === "user") {
      blocks.push({ kind: "user", message });
    } else if (["tool", "thinking"].includes(message.role) || ["tool", "thinking"].includes(message.kind ?? "")) {
      const last = blocks.at(-1);
      if (last?.kind === "tools") last.items.push(message);
      else blocks.push({ kind: "tools", id: message.id, items: [message] });
    } else {
      blocks.push({ kind: "assistant", message });
    }
  }
  return blocks;
}

function summarizeTools(items: StreamMessage[]) {
  let edits = 0;
  let commands = 0;
  let added = 0;
  let removed = 0;
  for (const item of items) {
    const text = item.text;
    if (/edit|write|patch|modify|file_change/i.test(text)) edits += 1;
    else if (/bash|exec|command|shell|run/i.test(text)) commands += 1;
    for (const line of text.split("\n")) {
      if (line.startsWith("+") && !line.startsWith("+++")) added += 1;
      if (line.startsWith("-") && !line.startsWith("---")) removed += 1;
    }
  }
  return { edits, commands, added, removed, total: items.length };
}

function ToolGroup({ items }: { items: StreamMessage[] }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const stats = summarizeTools(items);
  return <div className="wb-tool-summary">
    <button type="button" className="wb-tool-pill" aria-expanded={open} onClick={() => setOpen(v => !v)}>
      <span>
        {stats.edits > 0 || stats.commands > 0
          ? t("workspace.tool_summary_counts", { edits: stats.edits, commands: stats.commands })
          : t("workspace.tool_summary_items", { count: stats.total })}
      </span>
      {stats.added > 0 && <span className="wb-diff-add">+{stats.added}</span>}
      {stats.removed > 0 && <span className="wb-diff-del">-{stats.removed}</span>}
      {open ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
    </button>
    {open && <div className="wb-tool-detail">
      {items.map(item => item.role === "thinking" || item.kind === "thinking"
        ? <details key={item.key ?? item.id} className="wb-tool"><summary>{t("workspace.thinking")}</summary><MarkdownContent text={item.text} /></details>
        : <ToolCallCard key={item.key ?? item.id} text={item.text} />)}
    </div>}
  </div>;
}

export function ChatStream({ engine, messages, childrenList, onOpenChild }: {
  engine: string;
  messages: StreamMessage[];
  childrenList: SidebarChild[];
  onOpenChild: (child: SidebarChild) => void;
}) {
  const { t } = useI18n();
  const [subOpen, setSubOpen] = useState(false);
  const blocks = groupMessages(messages);
  const kind = toAgentKind(engine);

  return <>
    {childrenList.length > 0 && <div>
      <button type="button" className="wb-substrip" aria-expanded={subOpen} onClick={() => setSubOpen(v => !v)}>
        <span className="wb-substrip-left"><GitBranch size={13} />{t("workspace.subagents_count", { count: childrenList.length })}</span>
        {subOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
      </button>
      {subOpen && <div className="wb-substrip-list">
        {childrenList.map(child => <button key={child.id} type="button" className="wb-subtle" onClick={() => onOpenChild(child)}>
          {child.name} · {t(`workspace.status_${child.status}`)}
        </button>)}
      </div>}
    </div>}

    {blocks.map(block => {
      if (block.kind === "user") {
        return <div className="wb-bubble-user" key={block.message.key ?? block.message.id}>{block.message.text}</div>;
      }
      if (block.kind === "tools") {
        return <ToolGroup key={`tools-${block.id}`} items={block.items} />;
      }
      return <article className="wb-turn-assistant" key={block.message.key ?? block.message.id}>
        <div className="wb-turn-meta">
          <AgentIcon agent={kind} size={14} />
          <span>{engine}</span>
        </div>
        <div className="wb-turn-body"><MarkdownContent text={block.message.text} /></div>
      </article>;
    })}
  </>;
}
