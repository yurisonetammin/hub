import type { ReactNode } from "react";

/** Agent text is untrusted. React text nodes escape HTML, so this never uses innerHTML. */
export function MarkdownContent({ text }: { text: string }) {
  const chunks = text.split("```");
  return <div className="wb-md">{chunks.map((chunk, index) => index % 2 === 1
    ? <pre key={index}><code>{chunk.replace(/^[^\n]*\n?/, "")}</code></pre>
    : <div key={index}>{chunk.split("\n").map((line, lineNo) => <p key={lineNo}>{inline(line)}</p>)}</div>)}</div>;
}

function inline(line: string): ReactNode[] {
  return line.split(/(\*\*[^*]+\*\*)/g).map((part, index) =>
    part.startsWith("**") && part.endsWith("**") && part.length > 4
      ? <strong key={index}>{part.slice(2, -2)}</strong>
      : <span key={index}>{part}</span>);
}
