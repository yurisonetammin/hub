import { MarkdownContent } from "./MarkdownContent";

export function ToolCallCard({ text }: { text: string }) {
  return <details className="wb-tool"><summary>{text.split("\n")[0]}</summary><MarkdownContent text={text} /></details>;
}
