// The open document of the data editor: a lazily loaded tree with local edits on top, which are
// sent to the core in one go. Nothing touches the file before that.
import { createSignal } from "solid-js";
import { call } from "../../api/client";
import type { NbtEdit, NbtNode, NbtTarget, TagKind } from "../../api/types";
import { fromPreview, isContainer, itemKindOf, parseSnbt, printName, printSnbt, type Tag, toValue } from "./snbt";

const PAGE = 500;

export interface Node {
  id: number;
  kind: TagKind;
  name?: string;
  parent?: Node;
  /** Address in the saved file. Missing for what was added here. */
  origin?: string;
  /** Text of a simple value. */
  value: string;
  cut: boolean;
  /** Short text of a container. */
  preview: string;
  itemKind?: TagKind;
  kids: Node[];
  /** Children in the saved file, and how many of them arrived. */
  total: number;
  fetched: number;
  open: boolean;
  loading?: Promise<void>;
  /** As in the saved file, to tell what changed. */
  was?: { name?: string; value: string };
  /** Children of the saved file that were taken away. */
  gone: Node[];
  /** The node of the saved file that this one took the place of. */
  instead?: Node;
}
/** The row that loads the rest of a long list. */
export interface More {
  more: Node;
}
export type Row = Node | More;
export const isMore = (r: Row): r is More => "more" in r;

interface Step {
  edit: NbtEdit;
  undo: () => void;
  redo: () => void;
  node: Node;
}
export interface Change {
  path: string;
  kind: "added" | "removed" | "changed" | "renamed";
  before?: string;
  after?: string;
  node: Node;
}

let ids = 0;
const blank = (kind: TagKind, parent?: Node): Node => ({ id: ++ids, kind, parent, value: "", cut: false, preview: "", kids: [], total: 0, fetched: 0, open: false, gone: [] });

function fromCore(n: NbtNode, parent?: Node): Node {
  const node = blank(n.kind, parent);
  node.name = n.name ?? undefined;
  node.origin = n.path;
  node.itemKind = n.itemKind ?? undefined;
  if (isContainer(n.kind)) {
    node.total = n.count ?? 0;
    node.preview = n.preview;
  } else Object.assign(node, fromPreview(n.kind, n.preview));
  node.was = { name: node.name, value: node.value };
  if (n.children) {
    node.kids = n.children.map((c) => fromCore(c, node));
    node.fetched = node.kids.length;
  }
  return node;
}

export function fromTag(tag: Tag, name?: string, parent?: Node): Node {
  const node = blank(tag.kind, parent);
  node.name = name;
  if (typeof tag.value === "string") node.value = tag.value;
  else if (tag.kind === "compound") node.kids = (tag.value as [string, Tag][]).map(([k, v]) => fromTag(v, k, node));
  else {
    node.kids = (tag.value as Tag[]).map((v) => fromTag(v, undefined, node));
    node.itemKind = itemKindOf(tag.kind) ?? node.kids[0]?.kind;
  }
  return node;
}

export const isComplete = (n: Node) => n.fetched >= n.total;
export const countOf = (n: Node) => n.kids.length + (n.total - n.fetched);

export function pathOf(n: Node): string {
  if (!n.parent) return "";
  const head = pathOf(n.parent);
  return n.parent.kind === "compound" ? `${head}${head ? "." : ""}${printName(n.name!)}` : `${head}[${n.parent.kids.indexOf(n)}]`;
}

const replaced = (list: Node[], a: Node, b: Node) => list.map((x) => (x === a ? b : x));

export class Doc {
  root!: Node;
  file = "";
  size = 0;
  locked = false;
  backups = 0;
  private steps: Step[] = [];
  private at = 0;
  private bump: (fn: (v: number) => number) => void;
  /** Read it to follow every change of the tree. */
  version: () => number;

  constructor(readonly target: NbtTarget) {
    const [version, setVersion] = createSignal(0);
    this.version = version;
    this.bump = setVersion;
  }
  touch() {
    this.bump((v) => v + 1);
  }

  async load(reopen: string[] = []) {
    const doc = await call("nbt.read", { ...this.target, depth: 1, limit: PAGE });
    this.root = fromCore(doc.root);
    this.root.open = true;
    this.file = doc.file;
    this.size = doc.size;
    this.locked = doc.locked;
    this.backups = doc.backups;
    this.steps = [];
    this.at = 0;
    // Shallow ones first, so that a parent is there before its children are looked for.
    for (const p of reopen.sort((a, b) => a.length - b.length)) {
      const n = await this.find(p, false);
      if (n && isContainer(n.kind)) await this.open(n);
    }
    this.touch();
  }

  openPaths(): string[] {
    const out: string[] = [];
    const walk = (n: Node) => {
      if (!n.open || !isContainer(n.kind)) return;
      if (n.parent) out.push(pathOf(n));
      n.kids.forEach(walk);
    };
    walk(this.root);
    return out.slice(0, 60);
  }

  /** Load the next page of children. */
  more(n: Node): Promise<void> {
    if (isComplete(n) || n.origin === undefined) return Promise.resolve();
    n.loading ??= call("nbt.children", { ...this.target, at: n.origin, offset: n.fetched, limit: PAGE })
      .then(({ items, total }) => {
        n.kids.push(...items.map((c) => fromCore(c, n)));
        n.fetched += items.length;
        n.total = items.length ? total : n.fetched;
      })
      .finally(() => {
        n.loading = undefined;
        this.touch();
      });
    this.touch();
    return n.loading;
  }
  async all(n: Node) {
    while (!isComplete(n)) await this.more(n);
  }
  async open(n: Node, value = true) {
    n.open = value;
    this.touch();
    if (value && !n.kids.length) await this.more(n);
  }

  rows(): Row[] {
    const out: Row[] = [];
    const walk = (n: Node) => {
      out.push(n);
      if (!n.open) return;
      n.kids.forEach(walk);
      if (!isComplete(n)) out.push({ more: n });
    };
    walk(this.root);
    return out;
  }

  /** The node that a path of the saved file leads to, loading and opening what is on the way. */
  async find(origin: string, open = true): Promise<Node | undefined> {
    let n = this.root;
    while (n.origin !== origin) {
      const hit = (k: Node) => k.origin !== undefined && (k.origin === origin || (origin.startsWith(k.origin) && /[.[]/.test(origin[k.origin.length] ?? "")));
      let next = n.kids.find(hit);
      while (!next && !isComplete(n)) {
        await this.more(n);
        next = n.kids.find(hit);
      }
      if (!next) return undefined;
      if (open) n.open = true;
      n = next;
    }
    this.touch();
    return n;
  }

  // ---- edits ----

  private push(node: Node, edit: NbtEdit, redo: () => void, undo: () => void) {
    this.steps = [...this.steps.slice(0, this.at), { node, edit, redo, undo }];
    this.at++;
    redo();
    this.touch();
  }
  get dirty() {
    return this.at > 0;
  }
  get canRedo() {
    return this.at < this.steps.length;
  }
  undo(): Node | undefined {
    if (!this.at) return;
    const s = this.steps[--this.at]!;
    s.undo();
    this.touch();
    return s.node;
  }
  redo(): Node | undefined {
    const s = this.steps[this.at];
    if (!s) return;
    this.at++;
    s.redo();
    this.touch();
    return s.node;
  }
  edits = (): NbtEdit[] => this.steps.slice(0, this.at).map((s) => s.edit);

  setValue(n: Node, value: string) {
    const old = { value: n.value, cut: n.cut };
    if (value === n.value && !n.cut) return;
    this.push(
      n,
      { op: "set", path: pathOf(n), value: toValue({ kind: n.kind, value }) },
      () => Object.assign(n, { value, cut: false }),
      () => Object.assign(n, old),
    );
  }

  /** Put something else in the place of a node. Returns the new node. */
  replace(n: Node, tag: Tag): Node {
    const next = fromTag(tag, n.name, n.parent);
    next.instead = n.origin === undefined ? n.instead : n;
    next.open = n.open && isContainer(tag.kind);
    const parent = n.parent;
    this.push(
      next,
      { op: "set", path: pathOf(n), value: toValue(tag) },
      () => void (parent ? (parent.kids = replaced(parent.kids, n, next)) : (this.root = next)),
      () => void (parent ? (parent.kids = replaced(parent.kids, next, n)) : (this.root = n)),
    );
    return next;
  }

  remove(n: Node) {
    const p = n.parent!;
    const i = p.kids.indexOf(n);
    const saved = n.origin === undefined ? n.instead : n;
    this.push(
      n,
      { op: "remove", path: pathOf(n) },
      () => {
        p.kids = p.kids.filter((x) => x !== n);
        if (saved) p.gone.push(saved);
      },
      () => {
        p.kids = [...p.kids.slice(0, i), n, ...p.kids.slice(i)];
        if (saved) p.gone = p.gone.filter((x) => x !== saved);
      },
    );
  }

  rename(n: Node, name: string) {
    const old = n.name!;
    if (old === name) return;
    this.push(
      n,
      { op: "rename", path: pathOf(n), name },
      () => void (n.name = name),
      () => void (n.name = old),
    );
  }

  /** Add to a compound (with a name) or at the end of a list. */
  async add(p: Node, tag: Tag, name?: string): Promise<Node> {
    // The end of a list is only known once all of it is here.
    await this.all(p);
    const n = fromTag(tag, p.kind === "compound" ? name : undefined, p);
    const here = pathOf(p);
    const edit: NbtEdit = p.kind === "compound" ? { op: "insert", path: `${here}${here ? "." : ""}${printName(name!)}`, value: toValue(tag) } : { op: "append", path: here, value: toValue(tag) };
    p.open = true;
    const kind = p.itemKind;
    this.push(
      n,
      edit,
      () => {
        p.kids = [...p.kids, n];
        if (p.kind === "list" && (!kind || kind === "end")) p.itemKind = tag.kind;
      },
      () => {
        p.kids = p.kids.filter((x) => x !== n);
        p.itemKind = kind;
      },
    );
    return n;
  }

  /** Is anything inside different from the saved file? */
  private altered = (n: Node): boolean => n.origin === undefined || n.value !== n.was!.value || n.name !== n.was!.name || n.gone.length > 0 || n.kids.some(this.altered);

  /** The full tag, with local edits. */
  async tag(n: Node): Promise<Tag> {
    if (!isContainer(n.kind) && !n.cut) return { kind: n.kind, value: n.value };
    const arrayItem = n.parent?.kind.endsWith("_array");
    if (n.origin !== undefined && !arrayItem && (n.cut || !this.inside(n))) {
      const doc = await call("nbt.read", { ...this.target, at: n.origin, depth: 0, snbt: true });
      const tag = parseSnbt(doc.snbt!);
      // `[]` does not say what kind of list it was; the core does.
      return tag;
    }
    await this.all(n);
    if (n.kind === "compound") return { kind: n.kind, value: await Promise.all(n.kids.map(async (k): Promise<[string, Tag]> => [k.name!, await this.tag(k)])) };
    return { kind: n.kind, value: await Promise.all(n.kids.map((k) => this.tag(k))) };
  }
  private inside = (n: Node) => n.gone.length > 0 || n.kids.some(this.altered);

  /** The whole text of a string that arrived shortened. */
  async full(n: Node): Promise<string> {
    if (n.cut) {
      n.value = (await this.tag(n)).value as string;
      n.cut = false;
      n.was = { ...n.was, value: n.value };
      this.touch();
    }
    return n.value;
  }

  /** What saving would change, as a person would put it. */
  changes(): Change[] {
    const out: Change[] = [];
    const text = (n: Node) => (isContainer(n.kind) ? n.preview || short(n) : n.value);
    const walk = (n: Node) => {
      if (n.origin === undefined) {
        out.push({ path: pathOf(n), kind: n.instead ? "changed" : "added", before: n.instead && text(n.instead), after: text(n), node: n });
        return;
      }
      if (n.name !== n.was!.name) out.push({ path: pathOf(n), kind: "renamed", before: n.was!.name, after: n.name, node: n });
      if (n.value !== n.was!.value) out.push({ path: pathOf(n), kind: "changed", before: n.was!.value, after: n.value, node: n });
      for (const g of n.gone) out.push({ path: g.origin!, kind: "removed", before: text(g), node: n });
      n.kids.forEach(walk);
    };
    walk(this.root);
    return out;
  }
  status(n: Node): "added" | "changed" | undefined {
    if (n.origin === undefined) return n.instead ? "changed" : "added";
    return n.value !== n.was!.value || n.name !== n.was!.name ? "changed" : undefined;
  }
}

/** One line for a container that was made here. */
export function short(n: Node): string {
  if (n.kind === "compound") return n.kids.length ? `{${n.kids.slice(0, 6).map((k) => k.name).join(", ")}${n.kids.length > 6 ? ", …" : ""}}` : "{}";
  if (n.kids.some((k) => isContainer(k.kind))) return `[${n.kids.length} × ${n.itemKind ?? ""}]`;
  const text = printSnbt({ kind: n.kind, value: n.kids.slice(0, 8).map((k) => ({ kind: k.kind, value: k.value })) });
  return n.kids.length > 8 ? `${text.slice(0, -1)}, …]` : text;
}
