// The small part of Markdown that plugin panels may use, built as elements: nothing a plugin writes
// is ever parsed as HTML, and nothing is loaded.
import { For, type JSX } from "solid-js";
import { openExternal } from "../../../lib/files";

type Block = { kind: "h"; level: number; text: string } | { kind: "p"; text: string } | { kind: "list"; ordered: boolean; items: string[] } | { kind: "code"; text: string } | { kind: "quote"; text: string } | { kind: "hr" };

export function parse(source: string): Block[] {
  const out: Block[] = [];
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  for (let i = 0; i < lines.length; ) {
    const line = lines[i]!;
    if (!line.trim()) {
      i++;
      continue;
    }
    if (/^\s*```/.test(line)) {
      const body: string[] = [];
      for (i++; i < lines.length && !/^\s*```/.test(lines[i]!); i++) body.push(lines[i]!);
      i++;
      out.push({ kind: "code", text: body.join("\n") });
      continue;
    }
    const h = /^\s*(#{1,6})\s+(.*?)\s*#*$/.exec(line);
    if (h) {
      out.push({ kind: "h", level: Math.min(4, h[1]!.length + 1), text: h[2]! });
      i++;
      continue;
    }
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      out.push({ kind: "hr" });
      i++;
      continue;
    }
    const item = /^\s*([-*+]|\d{1,4}[.)])\s+(.*)$/;
    if (item.test(line)) {
      const items: string[] = [];
      const ordered = /^\s*\d/.test(line);
      for (; i < lines.length && lines[i]!.trim(); i++) {
        const m = item.exec(lines[i]!);
        if (m) items.push(m[2]!);
        else items[items.length - 1] += ` ${lines[i]!.trim()}`;
      }
      out.push({ kind: "list", ordered, items });
      continue;
    }
    const quote = /^\s*>/.test(line);
    const text: string[] = [];
    for (; i < lines.length && lines[i]!.trim() && !/^\s*(#{1,6}\s|```)/.test(lines[i]!); i++) text.push(lines[i]!.replace(/^\s*>\s?/, "").trim());
    if (!text.length) {
      text.push(line.trim());
      i++;
    }
    out.push({ kind: quote ? "quote" : "p", text: text.join(" ") });
  }
  return out;
}

const INLINE = /`([^`]+)`|\*\*(.+?)\*\*|__(.+?)__|\*([^*\s][^*]*)\*|\b_([^_\s][^_]*)_\b|\[([^\]]*)\]\((https:\/\/[^\s)]+)\)/;

function inline(text: string, depth = 0): JSX.Element {
  const out: JSX.Element[] = [];
  let rest = text;
  while (rest) {
    const m = depth < 5 ? INLINE.exec(rest) : null;
    if (!m) {
      out.push(rest);
      break;
    }
    if (m.index) out.push(rest.slice(0, m.index));
    if (m[1] !== undefined) out.push(<code>{m[1]}</code>);
    else if (m[2] ?? m[3]) out.push(<strong>{inline((m[2] ?? m[3])!, depth + 1)}</strong>);
    else if (m[4] ?? m[5]) out.push(<em>{inline((m[4] ?? m[5])!, depth + 1)}</em>);
    else {
      const url = m[7]!;
      out.push(
        <a
          href={url}
          title={url}
          onClick={(e) => {
            e.preventDefault();
            void openExternal(url);
          }}
        >
          {m[6] || url}
        </a>,
      );
    }
    rest = rest.slice(m.index + m[0].length);
  }
  return out;
}

export const Markdown = (props: { text: string }) => (
  <div class="prose">
    <For each={parse(props.text)}>
      {(b) => {
        switch (b.kind) {
          case "h":
            return b.level === 2 ? <h2>{inline(b.text)}</h2> : b.level === 3 ? <h3>{inline(b.text)}</h3> : <h4>{inline(b.text)}</h4>;
          case "list":
            return b.ordered ? <ol>{b.items.map((x) => <li>{inline(x)}</li>)}</ol> : <ul>{b.items.map((x) => <li>{inline(x)}</li>)}</ul>;
          case "code":
            return (
              <pre>
                <code>{b.text}</code>
              </pre>
            );
          case "quote":
            return <blockquote>{inline(b.text)}</blockquote>;
          case "hr":
            return <hr />;
          default:
            return <p>{inline(b.text)}</p>;
        }
      }}
    </For>
  </div>
);
