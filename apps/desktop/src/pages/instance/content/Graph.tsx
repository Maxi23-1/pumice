// Who needs whom. Two pictures: every mod in layers, with what holds the rest up at the bottom, and
// one mod between those that need it and those that it needs.
import { createMemo, createSignal, For, Show } from "solid-js";
import type { GraphEdge, GraphNode } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { navigate, query, setQuery } from "../../../lib/router";
import { Badge, Button, Empty, ErrorNote, MenuButton, openMenu, SearchField, Skeleton, useWidth } from "../../../ui/kit";
import { type InstData, useInst } from "../data";
import { EntryIcon, range, shortVersion } from "../parts";
import { discover } from "../problems";
import { rowMenu } from "./Content";
import { SubHead } from "./SubHead";

type Role = "mod" | "library" | "missing";
interface Model {
  nodes: Map<string, GraphNode>;
  /** Hard dependencies, and pairs that do not get along. */
  edges: GraphEdge[];
  needs: Map<string, GraphEdge[]>;
  neededBy: Map<string, GraphEdge[]>;
  clash: Map<string, GraphEdge[]>;
  role: (id: string) => Role;
  bad: Set<string>;
}

const isClash = (e: GraphEdge) => (e.kind === "breaks" || e.kind === "conflicts") && e.ok === false;
const isWrong = (e: GraphEdge) => e.kind === "missing" || (e.kind === "depends" && e.ok === false) || isClash(e);

function modelOf(d: InstData): Model | undefined {
  const g = d.graph();
  if (!g) return undefined;
  const real = new Set(g.edges.filter((e) => e.kind === "missing").map((e) => e.to));
  const nodes = new Map(g.nodes.filter((n) => n.kind === "mod" || (n.kind === "missing" && real.has(n.id))).map((n) => [n.id, n]));
  const edges = g.edges.filter((e) => nodes.has(e.from) && nodes.has(e.to) && e.from !== e.to && (e.kind === "depends" || e.kind === "missing" || isClash(e)));
  const by = (key: "from" | "to", pick: (e: GraphEdge) => boolean) => {
    const m = new Map<string, GraphEdge[]>();
    for (const e of edges.filter(pick)) m.set(e[key], [...(m.get(e[key]) ?? []), e]);
    return m;
  };
  const neededBy = by("to", (e) => !isClash(e));
  const clash = by("from", isClash);
  for (const e of edges.filter(isClash)) clash.set(e.to, [...(clash.get(e.to) ?? []), { ...e, from: e.to, to: e.from }]);
  // A few problems, such as "made for another Minecraft", are about one mod and not about a line.
  const bad = new Set([...edges.filter(isWrong).flatMap((e) => [e.from]), ...g.problems.filter((p) => p.severity === "error").map((p) => p.mods[0]!)]);
  return {
    nodes,
    edges,
    needs: by("from", (e) => !isClash(e)),
    neededBy,
    clash,
    role: (id) => (nodes.get(id)?.kind === "missing" ? "missing" : neededBy.has(id) ? "library" : "mod"),
    bad,
  };
}

export default function GraphView() {
  const d = useInst();
  const model = createMemo(() => modelOf(d));
  const focus = () => {
    const id = query().get("mod");
    return id && model()?.nodes.has(id) ? id : undefined;
  };
  const [text, setText] = createSignal("");
  const hits = createMemo(() => {
    const f = text().trim().toLowerCase();
    return f ? new Set([...(model()?.nodes.values() ?? [])].filter((n) => `${n.name} ${n.id}`.toLowerCase().includes(f)).map((n) => n.id)) : undefined;
  });
  const go = (id: string) => {
    setText("");
    setQuery({ mod: id });
  };
  return (
    <>
      <SubHead title={t("instance.graph")} hint={focus() ? undefined : t("instance.graphHint")} back={() => (focus() ? setQuery({ mod: null }) : navigate(d.at("content")))}>
        <SearchField
          value={text()}
          onInput={setText}
          placeholder={t("instance.graphSearch")}
          fieldStyle={{ width: "230px" }}
          onKeyDown={(e: KeyboardEvent) => {
            const first = hits()?.values().next().value;
            if (e.key === "Enter" && first) go(first);
          }}
        />
      </SubHead>
      <Show when={!d.graph.error()} fallback={<ErrorNote error={d.graph.error()} retry={d.graph.refetch} />}>
        <Show when={model()} fallback={<Show when={d.content() && !d.content()!.some((i) => i.entry.kind === "mod")} fallback={<Skeleton h="420px" r="18px" />}><Empty icon="waypoints" title={t("instance.graphEmpty")} /></Show>}>
          {(m) => (
            <Show when={focus() && !hits() ? focus() : undefined} keyed fallback={<Layers d={d} m={m()} hits={hits()} onOpen={go} />}>
              {(id) => <Around d={d} m={m()} id={id} onOpen={go} />}
            </Show>
          )}
        </Show>
      </Show>
    </>
  );
}

// ---- every mod ----------------------------------------------------------------------------------

const H = 36;
interface Spot {
  id: string;
  x: number;
  y: number;
  w: number;
}
interface Band {
  key: "mods" | "libraries" | "alone";
  y: number;
}

let ruler: CanvasRenderingContext2D | null | undefined;
function widthOf(text: string): number {
  if (ruler === undefined) {
    ruler = document.createElement("canvas").getContext("2d");
    if (ruler) ruler.font = `620 13px ${getComputedStyle(document.body).fontFamily}`;
  }
  return Math.min(190, Math.ceil(ruler?.measureText(text).width ?? text.length * 7)) + 58;
}

function layout(m: Model, width: number): { spots: Map<string, Spot>; bands: Band[]; height: number } {
  const level = new Map<string, number>();
  const depth = (id: string, trail: Set<string>): number => {
    const known = level.get(id);
    if (known !== undefined) return known;
    if (trail.has(id)) return 0;
    const inner = new Set(trail).add(id);
    const v = Math.max(-1, ...(m.neededBy.get(id) ?? []).map((e) => depth(e.from, inner))) + 1;
    level.set(id, v);
    return v;
  };
  const linked = (id: string) => m.needs.has(id) || m.neededBy.has(id) || m.clash.has(id);
  const rows: string[][] = [];
  const alone: string[] = [];
  for (const id of m.nodes.keys()) linked(id) ? (rows[depth(id, new Set())] ??= []).push(id) : alone.push(id);

  const spots = new Map<string, Spot>();
  const bands: Band[] = [];
  let y = 0;
  const name = (id: string) => m.nodes.get(id)!.name;
  const place = (ids: string[]) => {
    let line: Spot[] = [];
    const flush = () => {
      const used = line.reduce((n, s) => n + s.w + 10, -10);
      let x = Math.max(0, (width - used) / 2);
      for (const s of line) {
        s.x = x;
        s.y = y;
        x += s.w + 10;
        spots.set(s.id, s);
      }
      y += H + 14;
      line = [];
    };
    for (const id of ids) {
      const w = Math.min(width, widthOf(name(id)));
      if (line.length && line.reduce((n, s) => n + s.w + 10, w) > width) flush();
      line.push({ id, x: 0, y: 0, w });
    }
    if (line.length) flush();
  };
  rows.forEach((ids, n) => {
    if (n <= 1) {
      y += 30;
      bands.push({ key: n ? "libraries" : "mods", y: y - 30 });
    }
    // Keep things near what they are tied to, so that lines stay short.
    const pull = (id: string) => {
      const xs = (m.neededBy.get(id) ?? []).map((e) => spots.get(e.from)).filter((s): s is Spot => !!s).map((s) => s.x + s.w / 2);
      return xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : width / 2;
    };
    const shared = (id: string) => (m.needs.get(id) ?? []).map((e) => e.to).sort((a, b) => (m.neededBy.get(a)?.length ?? 0) - (m.neededBy.get(b)?.length ?? 0))[0] ?? "";
    place(ids.sort((a, b) => (n ? pull(a) - pull(b) : shared(a).localeCompare(shared(b))) || name(a).localeCompare(name(b))));
    y += 34;
  });
  if (alone.length) {
    bands.push({ key: "alone", y });
    y += 30;
    place(alone.sort((a, b) => name(a).localeCompare(name(b))));
  }
  return { spots, bands, height: y };
}

function Layers(props: { d: InstData; m: Model; hits: Set<string> | undefined; onOpen: (id: string) => void }) {
  const [ref, width] = useWidth();
  const [over, setOver] = createSignal<string>();
  const plan = createMemo(() => (width() ? layout(props.m, width()) : undefined));
  const near = createMemo(() => {
    const id = over();
    if (!id) return undefined;
    return new Set([id, ...props.m.edges.filter((e) => e.from === id || e.to === id).flatMap((e) => [e.from, e.to])]);
  });
  const lines = createMemo(() => {
    const p = plan();
    if (!p) return [];
    return props.m.edges.map((e) => {
      const [a, b] = [p.spots.get(e.from)!, p.spots.get(e.to)!];
      const [x1, x2] = [a.x + a.w / 2, b.x + b.w / 2];
      const down = b.y >= a.y;
      const [y1, y2] = [a.y + (down ? H : 0), b.y + (down ? 0 : H)];
      const bend = Math.max(18, Math.abs(y2 - y1) / 2);
      // Neighbours on one row are joined by an arc below them.
      const d = a.y === b.y ? `M${x1} ${a.y + H}C${x1} ${a.y + H + 24} ${x2} ${a.y + H + 24} ${x2} ${a.y + H}` : `M${x1} ${y1}C${x1} ${y1 + (down ? bend : -bend)} ${x2} ${y2 - (down ? bend : -bend)} ${x2} ${y2}`;
      return { e, d };
    });
  });
  const dim = (id: string) => (props.hits ? !props.hits.has(id) : near() ? !near()!.has(id) : false);
  return (
    <>
      <div class="ins-legend">
        <span data-role="mod">{t("instance.roleMod")}</span>
        <span data-role="library">{t("instance.roleLibrary")}</span>
        <span data-role="missing">{t("instance.roleMissing")}</span>
        <span data-role="bad">{t("instance.roleBad")}</span>
      </div>
      <div class="ins-graph" ref={ref} style={{ height: `${plan()?.height ?? 400}px` }} onPointerLeave={() => setOver()}>
        <svg width={width()} height={plan()?.height ?? 0} aria-hidden="true">
          <For each={lines()}>
            {(l) => {
              const on = () => over() === l.e.from || over() === l.e.to;
              return <path d={l.d} data-bad={isWrong(l.e) ? "" : undefined} data-on={on() ? "" : undefined} data-dim={(over() || props.hits) && !on() ? "" : undefined} />;
            }}
          </For>
        </svg>
        <For each={plan()?.bands ?? []}>
          {(b) => (
            <div class="ins-band" style={{ top: `${b.y}px` }}>
              {t(`instance.band_${b.key}`)}
            </div>
          )}
        </For>
        <For each={[...(plan()?.spots.values() ?? [])]}>
          {(s) => {
            const n = () => props.m.nodes.get(s.id)!;
            return (
              <button
                type="button"
                class="ins-node"
                data-role={props.m.role(s.id)}
                data-bad={props.m.bad.has(s.id) ? "" : undefined}
                data-dim={dim(s.id) ? "" : undefined}
                style={{ transform: `translate(${s.x}px, ${s.y}px)`, width: `${s.w}px` }}
                onPointerEnter={() => setOver(s.id)}
                onFocus={() => setOver(s.id)}
                onClick={() => props.onOpen(s.id)}
                onContextMenu={(e) => {
                  const item = n().path && props.d.item(n().path!);
                  if (item) openMenu(e, rowMenu(props.d, item));
                }}
              >
                <EntryIcon url={n().iconUrl} name={n().name} size={24} />
                <span class="truncate">{n().name}</span>
              </button>
            );
          }}
        </For>
      </div>
    </>
  );
}

// ---- one mod ------------------------------------------------------------------------------------

const STEP = 58;

function Around(props: { d: InstData; m: Model; id: string; onOpen: (id: string) => void }) {
  const [ref, width] = useWidth();
  const node = () => props.m.nodes.get(props.id)!;
  const item = () => (node().path ? props.d.item(node().path!) : undefined);
  const byName = (l: { id: string; e: GraphEdge }[]) => l.sort((a, b) => Number(isWrong(b.e)) - Number(isWrong(a.e)) || props.m.nodes.get(a.id)!.name.localeCompare(props.m.nodes.get(b.id)!.name));
  const left = createMemo(() => byName((props.m.neededBy.get(props.id) ?? []).map((e) => ({ id: e.from, e }))));
  const right = createMemo(() => byName([...(props.m.needs.get(props.id) ?? []), ...(props.m.clash.get(props.id) ?? [])].map((e) => ({ id: e.to, e }))));
  const side = () => Math.min(270, Math.max(150, width() * 0.3));
  const mid = () => Math.min(300, width() - 2 * side() - 80);
  const height = () => Math.max(300, Math.max(left().length, right().length) * STEP);
  const top = (n: number, i: number) => (height() - n * STEP) / 2 + i * STEP;
  const mc = () => props.d.inst().mcVersion;
  const note = (e: GraphEdge) =>
    e.kind === "missing" ? t("instance.notInstalled") : isClash(e) ? t("instance.doesNotWork") : e.ok === false ? t("instance.wants", { v: shortVersion(range(e.ranges), mc()) }) : e.ranges.length && e.ranges[0] !== "*" ? shortVersion(range(e.ranges), mc()) : t("instance.anyVersion");
  const Side = (p: { list: { id: string; e: GraphEdge }[]; at: "left" | "right" }) => (
    <For each={p.list}>
      {(r, i) => {
        const n = () => props.m.nodes.get(r.id)!;
        return (
          <button
            type="button"
            class="ins-near"
            data-role={props.m.role(r.id)}
            data-bad={isWrong(r.e) ? "" : undefined}
            style={{ top: `${top(p.list.length, i()) + 5}px`, [p.at]: 0, width: `${side()}px`, height: `${STEP - 10}px` }}
            onClick={() => props.onOpen(r.id)}
          >
            <EntryIcon url={n().iconUrl} name={n().name} size={28} />
            <span class="grow">
              <b class="truncate">{n().name}</b>
              <span class="truncate">{note(r.e)}</span>
            </span>
          </button>
        );
      }}
    </For>
  );
  const curve = (from: number, y: number, to: number) => {
    const c = height() / 2;
    const m = (from + to) / 2;
    return `M${from} ${y}C${m} ${y} ${m} ${c} ${to} ${c}`;
  };
  return (
    <>
      <div class="ins-near-heads">
        <span>{t("instance.needIt", { count: left().length })}</span>
        <span>{t("instance.itNeeds", { count: right().length })}</span>
      </div>
      <div class="ins-around" ref={ref} style={{ height: `${height()}px` }}>
        <svg width={width()} height={height()} aria-hidden="true">
          <For each={left()}>{(r, i) => <path data-bad={isWrong(r.e) ? "" : undefined} d={curve(side(), top(left().length, i()) + STEP / 2, (width() - mid()) / 2)} />}</For>
          <For each={right()}>{(r, i) => <path data-bad={isWrong(r.e) ? "" : undefined} d={curve(width() - side(), top(right().length, i()) + STEP / 2, (width() + mid()) / 2)} />}</For>
        </svg>
        <Side list={left()} at="left" />
        <div class="ins-centre" data-role={props.m.role(props.id)} data-bad={props.m.bad.has(props.id) ? "" : undefined} style={{ width: `${mid()}px` }}>
          <EntryIcon url={node().iconUrl} name={node().name} size={56} />
          <b>{node().name}</b>
          <span class="muted num">{shortVersion(node().version, mc())}</span>
          <Show when={item()} fallback={<Badge tone="danger">{t("instance.notInstalled")}</Badge>}>
            {(it) => (
              <>
                <p class="soft clamp-2">{it().description}</p>
                <MenuButton size="s" iconEnd="chevron-down" align="start" items={() => rowMenu(props.d, it())}>
                  {t("instance.actions")}
                </MenuButton>
              </>
            )}
          </Show>
          <Show when={node().kind === "missing"}>
            <Button size="s" tone="soft" icon="search" onClick={() => discover(props.d.id, "mod", props.id)}>
              {t("instance.findIt")}
            </Button>
          </Show>
        </div>
        <Side list={right()} at="right" />
        <Show when={!left().length}>
          <span class="ins-near-none" style={{ left: 0, width: `${side()}px` }}>{t("instance.nobodyNeeds")}</span>
        </Show>
        <Show when={!right().length}>
          <span class="ins-near-none" style={{ right: 0, width: `${side()}px` }}>{t("instance.needsNothing")}</span>
        </Show>
      </div>
    </>
  );
}
