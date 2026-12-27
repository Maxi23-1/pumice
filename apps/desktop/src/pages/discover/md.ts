// Markdown to HTML, for the descriptions people write on Modrinth and Hangar. It covers what those
// pages use, HTML mixed in included. The output is NOT safe by itself: Rich.tsx rebuilds it from a
// list of allowed elements before anything reaches the page.

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

type Refs = Map<string, string>;

/** Private-use characters stand for finished pieces while the rest of the line is worked on. */
const HOLD = "\uE000";
const HELD = /\uE000(\d+)\uE000/g;

const BLOCK_TAG =
  /^ {0,3}<\/?(address|article|aside|blockquote|body|center|dd|details|div|dl|dt|figure|figcaption|footer|h[1-6]|header|hr|iframe|li|main|nav|ol|p|picture|section|source|style|script|summary|table|tbody|td|tfoot|th|thead|tr|ul|video)\b|^ {0,3}<!--/i;
const FENCE = /^ {0,3}(`{3,}|~{3,})\s*([\w+-]*)/;
const HEADING = /^ {0,3}(#{1,6})(?:\s+|$)(.*?)\s*#*\s*$/;
const RULE = /^ {0,3}([-*_])(?:\s*\1){2,}\s*$/;
const ITEM = /^( {0,3})([-*+]|\d{1,9}[.)])(\s+|$)(.*)$/;
const TABLE_LINE = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;

export function markdown(source: string): string {
  const refs: Refs = new Map();
  const lines = source
    .replace(/\r\n?/g, "\n")
    .replace(/\uE000/g, "")
    .replace(/\t/g, "    ")
    .split("\n")
    .filter((l) => {
      const m = /^ {0,3}\[([^\]^]+)\]:\s*<?(\S+?)>?(?:\s+["'(].*["')])?\s*$/.exec(l);
      if (m) refs.set(m[1]!.toLowerCase(), m[2]!);
      return !m;
    });
  return blocks(lines, refs, 0);
}

function blocks(lines: string[], refs: Refs, depth: number): string {
  // Nobody nests this deep on purpose.
  if (depth > 12) return `<p>${esc(lines.join(" "))}</p>`;
  const out: string[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!;
    if (!line.trim()) {
      i++;
      continue;
    }
    const fence = FENCE.exec(line);
    if (fence) {
      const end = new RegExp(`^ {0,3}${fence[1]![0]}{${fence[1]!.length},}\\s*$`);
      const body: string[] = [];
      i++;
      while (i < lines.length && !end.test(lines[i]!)) body.push(lines[i++]!);
      i++;
      out.push(`<pre><code>${esc(body.join("\n"))}</code></pre>`);
      continue;
    }
    if (/^ {4}/.test(line)) {
      const body: string[] = [];
      while (i < lines.length && (/^ {4}/.test(lines[i]!) || !lines[i]!.trim())) body.push(lines[i++]!.slice(4));
      out.push(`<pre><code>${esc(body.join("\n").trimEnd())}</code></pre>`);
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      const n = heading[1]!.length;
      out.push(`<h${n}>${inline(heading[2]!, refs)}</h${n}>`);
      i++;
      continue;
    }
    if (RULE.test(line)) {
      out.push("<hr>");
      i++;
      continue;
    }
    if (/^ {0,3}>/.test(line)) {
      const body: string[] = [];
      while (i < lines.length && lines[i]!.trim() && (/^ {0,3}>/.test(lines[i]!) || !starts(lines[i]!))) body.push(lines[i++]!.replace(/^ {0,3}> ?/, ""));
      out.push(`<blockquote>${blocks(body, refs, depth + 1)}</blockquote>`);
      continue;
    }
    if (ITEM.test(line)) {
      const [html, next] = list(lines, i, refs, depth);
      out.push(html);
      i = next;
      continue;
    }
    if (BLOCK_TAG.test(line)) {
      // HTML goes through until a blank line, as Markdown says. Text inside it still gets its links.
      const body: string[] = [];
      while (i < lines.length && lines[i]!.trim()) body.push(lines[i++]!);
      out.push(inline(body.join("\n"), refs, true));
      continue;
    }
    if (line.includes("|") && i + 1 < lines.length && TABLE_LINE.test(lines[i + 1]!) && lines[i + 1]!.includes("-")) {
      const align = cells(lines[i + 1]!).map((c) => (/^:-+:$/.test(c) ? "center" : /-:$/.test(c) ? "right" : ""));
      const row = (l: string, tag: string) =>
        `<tr>${cells(l)
          .slice(0, align.length)
          .map((c, n) => `<${tag}${align[n] ? ` align="${align[n]}"` : ""}>${inline(c, refs)}</${tag}>`)
          .join("")}</tr>`;
      const head = row(line, "th");
      const body: string[] = [];
      i += 2;
      while (i < lines.length && lines[i]!.trim() && lines[i]!.includes("|")) body.push(row(lines[i++]!, "td"));
      out.push(`<table><thead>${head}</thead><tbody>${body.join("")}</tbody></table>`);
      continue;
    }
    const text: string[] = [line];
    i++;
    let level = 0;
    while (i < lines.length && lines[i]!.trim()) {
      const under = /^ {0,3}(=+|-+)\s*$/.exec(lines[i]!);
      if (under) {
        level = under[1]![0] === "=" ? 1 : 2;
        i++;
        break;
      }
      if (starts(lines[i]!)) break;
      text.push(lines[i++]!);
    }
    const body = inline(text.map((l) => l.replace(/^\s+/, "")).join("\n"), refs);
    out.push(level ? `<h${level}>${body}</h${level}>` : `<p>${body}</p>`);
  }
  return out.join("\n");
}

/** Lines that end a paragraph without a blank line. */
const starts = (l: string) => {
  const item = ITEM.exec(l);
  return FENCE.test(l) || HEADING.test(l) || RULE.test(l) || /^ {0,3}>/.test(l) || BLOCK_TAG.test(l) || (!!item && !!item[4] && !/^\d/.test(item[2]!)) || /^ {0,3}1[.)]\s+\S/.test(l);
};

const cells = (l: string) =>
  l
    .trim()
    .replace(/^\||\|$/g, "")
    .split(/(?<!\\)\|/)
    .map((c) => c.trim().replace(/\\\|/g, "|"));

function list(lines: string[], from: number, refs: Refs, depth: number): [string, number] {
  const first = ITEM.exec(lines[from]!)!;
  const ordered = /\d/.test(first[2]!);
  const items: string[][] = [];
  let loose = false;
  let i = from;
  while (i < lines.length) {
    const m = ITEM.exec(lines[i]!);
    if (!m || /\d/.test(m[2]!) !== ordered || RULE.test(lines[i]!)) break;
    const indent = m[1]!.length + m[2]!.length + (m[4] ? Math.min(m[3]!.length, 4) : 1);
    const body = [m[4]!];
    i++;
    while (i < lines.length) {
      const l = lines[i]!;
      if (!l.trim()) {
        // A blank line stays in the list only when something indented, or another item, follows.
        let n = i;
        while (n < lines.length && !lines[n]!.trim()) n++;
        const next = lines[n];
        if (next === undefined) break;
        if (/^ */.exec(next)![0].length >= Math.min(indent, 2) && !ITEM.test(next)) {
          body.push("");
          loose = true;
          i = n;
          continue;
        }
        if (ITEM.test(next) && /^ */.exec(next)![0].length >= indent) {
          i = n;
          continue;
        }
        break;
      }
      const lead = /^ */.exec(l)![0].length;
      if (lead >= indent) body.push(l.slice(indent));
      else if (lead >= 2 && ITEM.test(l.slice(2)) && lead > m[1]!.length + 1) body.push(l.trimStart());
      else if (ITEM.test(l) || starts(l)) break;
      else body.push(l.trimStart());
      i++;
    }
    items.push(body);
    let n = i;
    while (n < lines.length && !lines[n]!.trim()) n++;
    if (n > i && n < lines.length && ITEM.test(lines[n]!) && /^ */.exec(lines[n]!)![0].length <= first[1]!.length + 1) i = n;
  }
  const html = items.map((body) => {
    const task = /^\[([ xX])\]\s+/.exec(body[0]!);
    if (task) body[0] = body[0]!.slice(task[0].length);
    let inner = blocks(body, refs, depth + 1);
    if (!loose) inner = inner.replace(/^<p>([\s\S]*?)<\/p>/, "$1");
    return `<li>${task ? (task[1] === " " ? "☐ " : "☑ ") : ""}${inner}</li>`;
  });
  const start = ordered ? Number.parseInt(first[2]!, 10) : 1;
  return [ordered ? `<ol${start !== 1 ? ` start="${start}"` : ""}>${html.join("")}</ol>` : `<ul>${html.join("")}</ul>`, i];
}

function inline(source: string, refs: Refs, html = false): string {
  const held: string[] = [];
  const hold = (s: string) => `${HOLD}${held.push(s) - 1}${HOLD}`;
  const link = (href: string, body: string) => `${hold(`<a href="${esc(href)}">`)}${body}${hold("</a>")}`;
  let s = source;
  if (!html) s = s.replace(/\\([!-/:-@[-`{-~])/g, (_, c: string) => hold(esc(c)));
  s = s.replace(/(`+)([\s\S]*?[^`])\1(?!`)/g, (_, __, code: string) => hold(`<code>${esc(code.replace(/\n/g, " ").trim())}</code>`));
  s = s.replace(/<!--[\s\S]*?-->/g, "");
  s = s.replace(/<(https?:\/\/[^\s<>]+)>/g, (_, u: string) => link(u, esc(u)));
  // Tags keep their attributes as they are; the sanitiser reads them later.
  s = s.replace(/<\/?[a-zA-Z][\w-]*(?:\s+[^<>]*?)?\s*\/?>/g, (tag) => hold(tag));
  s = s.replace(/<(?!\/?[a-zA-Z])/g, "&lt;");

  const target = "\\(\\s*<?((?:[^()\\s<>]|\\([^()\\s]*\\))*)>?(?:\\s+(?:\"[^\"]*\"|'[^']*'))?\\s*\\)";
  s = s.replace(new RegExp(`!\\[([^\\]]*)\\]${target}`, "g"), (_, alt: string, src: string) => hold(`<img src="${esc(src)}" alt="${esc(alt.replace(HELD, ""))}">`));
  s = s.replace(/!\[([^\]]*)\]\[([^\]]*)\]/g, (all, alt: string, id: string) => {
    const src = refs.get((id || alt).toLowerCase());
    return src ? hold(`<img src="${esc(src)}" alt="${esc(alt)}">`) : all;
  });
  s = s.replace(new RegExp(`\\[((?:[^\\[\\]]|\\[[^\\[\\]]*\\])*)\\]${target}`, "g"), (_, body: string, href: string) => link(href, body));
  if (refs.size)
    s = s.replace(/\[([^\]]+)\](?:\[([^\]]*)\])?/g, (all, body: string, id?: string) => {
      const href = refs.get((id || body).toLowerCase());
      return href ? link(href, body) : all;
    });
  s = s.replace(/(^|[\s(])(https?:\/\/[^\s<>\uE000]+[^\s<>\uE000.,;:!?)"'*_])/g, (_, before: string, u: string) => before + link(u, esc(u)));

  s = s
    .replace(/\*\*\*(?=\S)([\s\S]*?\S)\*\*\*/g, "<strong><em>$1</em></strong>")
    .replace(/\*\*(?=\S)([\s\S]*?\S)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[^\w])__(?=\S)([\s\S]*?\S)__(?!\w)/g, "$1<strong>$2</strong>")
    .replace(/\*(?=[^\s*])([^*]*?[^\s*])\*/g, "<em>$1</em>")
    .replace(/(^|[^\w])_(?=[^\s_])([^_]*?[^\s_])_(?!\w)/g, "$1<em>$2</em>")
    .replace(/~~(?=\S)([\s\S]*?\S)~~/g, "<del>$1</del>");
  if (!html) s = s.replace(/(?: {2,}|\\)\n/g, "<br>\n");
  // A piece can hold others: an image inside a link, for example.
  for (let n = 0; n < 5 && s.includes(HOLD); n++) s = s.replace(HELD, (_, k: string) => held[Number(k)] ?? "");
  return s;
}
