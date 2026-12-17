import type { ReactNode } from "react";

/** Agent text is untrusted. React text nodes escape HTML, so this never uses innerHTML. */
export function MarkdownContent({ text }: { text: string }) {
  const chunks = text.split("```");
  return <div className="wb-md">{chunks.map((chunk, index) => index % 2 === 1
    ? <pre key={index}><code>{chunk.replace(/^[^\n]*\n/, "")}</code></pre>
    : <div key={index}>{lines(chunk)}</div>)}</div>;
}

function lines(chunk: string): ReactNode[] {
  const blocks: ReactNode[] = [];
  let bullets: ReactNode[] = [];
  function flush() {
    if (bullets.length) blocks.push(<ul key={blocks.length}>{bullets}</ul>);
    bullets = [];
  }
  for (const line of chunk.split("\n")) {
    const item = line.match(/^[-*] +(.+)/);
    if (item) bullets.push(<li key={bullets.length}>{inline(item[1])}</li>);
    else {
      flush();
      blocks.push(<p key={blocks.length}>{inline(line)}</p>);
    }
  }
  flush();
  return blocks;
}

function inline(line: string): ReactNode[] {
  return line.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).map((part, index) => {
    if (index % 2 === 0) return part;
    return part.startsWith("`")
      ? <code key={index}>{part.slice(1, -1)}</code>
      : <strong key={index}>{part.slice(2, -2)}</strong>;
  });
}
