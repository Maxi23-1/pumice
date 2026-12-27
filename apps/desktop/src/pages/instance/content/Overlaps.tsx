// Mods that change the same piece of the game. Nearly all of these get along; the page says so first
// and shows code names last.
import { createMemo, createSignal, For, Show } from "solid-js";
import type { ClassOverlap, MixinReport, Risk } from "../../../api/types";
import { num, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate, query, setQuery } from "../../../lib/router";
import { Badge, Button, Callout, Empty, ErrorNote, Icon, SearchField, Segmented, Skeleton } from "../../../ui/kit";
import { type InstData, useInst } from "../data";
import * as ops from "../ops";
import { EntryIcon } from "../parts";
import { SubHead } from "./SubHead";

const RANK: Record<Risk, number> = { high: 2, medium: 1, low: 0 };

interface Pair {
  key: string;
  a: string;
  b: string;
  risk: Risk;
  /** Pieces of the game both change, riskiest first. */
  spots: { o: ClassOverlap; risk: Risk; methods: ClassOverlap["methods"] }[];
}

/** The report speaks of mod ids, bundled ones included; people know files. */
function pairsOf(r: MixinReport): Pair[] {
  const file = new Map(r.mods.map((m) => [m.id, m.path]));
  const out = new Map<string, Pair>();
  for (const o of r.overlaps) {
    const files = [...new Set(o.mods.map((m) => file.get(m)).filter((f): f is string => !!f))].sort();
    for (let i = 0; i < files.length; i++)
      for (let j = i + 1; j < files.length; j++) {
        const [a, b] = [files[i]!, files[j]!];
        const methods = o.methods
          .map((m) => ({ ...m, patches: m.patches.filter((p) => file.get(p.modId) === a || file.get(p.modId) === b) }))
          .filter((m) => new Set(m.patches.map((p) => file.get(p.modId))).size === 2);
        // The risk of the class may come from a third mod.
        const risk = methods.reduce<Risk>((w, m) => {
          const cuts = m.patches.filter((p) => p.kind === "overwrite" || p.kind === "redirect");
          const both = new Set(cuts.map((p) => file.get(p.modId))).size === 2;
          const own: Risk = m.risk === "high" && !both ? (cuts.length ? "medium" : "low") : m.risk;
          return RANK[own] > RANK[w] ? own : w;
        }, "low");
        const key = `${a}|${b}`;
        const p = out.get(key) ?? { key, a, b, risk: "low" as Risk, spots: [] };
        p.spots.push({ o, risk, methods });
        if (RANK[risk] > RANK[p.risk]) p.risk = risk;
        out.set(key, p);
      }
  }
  const list = [...out.values()];
  for (const p of list) p.spots.sort((x, y) => RANK[y.risk] - RANK[x.risk] || y.methods.length - x.methods.length);
  return list.sort((x, y) => RANK[y.risk] - RANK[x.risk] || y.spots.length - x.spots.length);
}

/** `PalettedContainerMixin` tells more than `class_2841`. */
function areaOf(o: ClassOverlap): string {
  const plain = (s: string) =>
    s
      .replace(/^(Mixin|Accessor)_?|(Mixin|Accessor|Invoker|MixinPlugin)$/g, "")
      .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
      .replace(/[_$]+/g, " ")
      .trim()
      .toLowerCase();
  if (!/^class_\d+/.test(o.label)) return plain(o.label.split(".").pop()!) || o.label;
  const names = o.methods.flatMap((m) => m.patches.map((p) => plain(p.mixin.split(/[.$]/).pop()!))).filter((n) => n && !/^class \d/.test(n));
  return names.sort((a, b) => a.length - b.length)[0] ?? "";
}

export default function Overlaps() {
  const d = useInst();
  const report = useQuery("content.mixins", () => ({ instance: d.id }), { on: (e) => e.type === "contentChanged" && e.instance === d.id });
  const pairs = createMemo(() => (report() ? pairsOf(report()!) : undefined));
  const all = () => query().get("all") === "1";
  const [text, setText] = createSignal("");
  const nameOf = (path: string) => d.item(path)?.entry.name ?? path.split("/").pop()!;
  const notable = () => pairs()?.filter((p) => p.risk !== "low").length ?? 0;
  const high = () => pairs()?.filter((p) => p.risk === "high").length ?? 0;
  const shown = createMemo(() => {
    const f = text().trim().toLowerCase();
    return (pairs() ?? []).filter((p) => (all() || p.risk !== "low") && (!f || `${nameOf(p.a)} ${nameOf(p.b)}`.toLowerCase().includes(f)));
  });
  const [limit, setLimit] = createSignal(40);
  return (
    <>
      <SubHead title={t("instance.overlaps")} back={() => navigate(d.at("content"))} />
      <Show when={!report.error()} fallback={<ErrorNote error={report.error()} retry={report.refetch} />}>
        <Show when={pairs()} fallback={<Skeleton h="320px" r="18px" />}>
          <Show when={pairs()!.length} fallback={<Empty icon="layers" title={t("instance.noOverlaps")}>{t("instance.noOverlapsBody")}</Empty>}>
            <Callout tone={high() ? "info" : "ok"} icon={high() ? "lightbulb" : "circle-check"} title={t(high() ? "instance.overlapsTitle" : "instance.overlapsFine", { count: high() })}>
              {t("instance.overlapsBody")}
            </Callout>
            <div class="ins-tools" style={{ margin: "18px 0 12px" }}>
              <Segmented
                label={t("common.filter")}
                value={all() ? "all" : "notable"}
                onChange={(v) => setQuery({ all: v === "all" ? "1" : null })}
                options={[
                  { value: "notable", label: `${t("instance.goodToKnow")} ${num(notable())}` },
                  { value: "all", label: `${t("common.all")} ${num(pairs()!.length)}` },
                ]}
              />
              <span class="grow" />
              <SearchField value={text()} onInput={setText} placeholder={t("instance.graphSearch")} fieldStyle={{ width: "230px" }} />
            </div>
            <Show when={shown().length} fallback={<Empty icon="circle-check" title={text() ? t("common.noResults") : t("instance.onlyHarmless")} />}>
              <div class="list">
                <For each={shown().slice(0, limit())}>{(p) => <PairRow d={d} p={p} name={nameOf} mods={report()!.mods} />}</For>
                <Show when={shown().length > limit()}>
                  <button type="button" class="ins-problem ins-link" onClick={() => setLimit(limit() + 100)}>
                    {t("instance.showMore", { count: shown().length - limit() })}
                  </button>
                </Show>
              </div>
            </Show>
          </Show>
        </Show>
      </Show>
    </>
  );
}

const TONE = { high: "warn", medium: "info", low: undefined } as const;

function PairRow(props: { d: InstData; p: Pair; name: (path: string) => string; mods: MixinReport["mods"] }) {
  const [open, setOpen] = createSignal(false);
  const [code, setCode] = createSignal(false);
  const p = props.p;
  const areas = createMemo(() => [...new Set(p.spots.map((s) => areaOf(s.o)).filter(Boolean))]);
  const names = () => ({ a: props.name(p.a), b: props.name(p.b) });
  const who = (id: string) => props.name(props.mods.find((m) => m.id === id)?.path ?? id);
  const worst = () => p.spots.filter((s) => s.risk === p.risk).length;
  return (
    <div class="ins-pair">
      <button type="button" class="ins-pair-head" aria-expanded={open()} onClick={() => setOpen(!open())}>
        <span class="ins-duo">
          <EntryIcon url={props.d.item(p.a)?.iconUrl} name={names().a} size={32} />
          <EntryIcon url={props.d.item(p.b)?.iconUrl} name={names().b} size={32} />
        </span>
        <span class="grow">
          <b class="truncate">{t("instance.andPair", names())}</b>
          <span class="muted truncate">{t(`instance.pair_${p.risk}`, { count: worst() })}</span>
        </span>
        <Badge tone={TONE[p.risk]}>{t(`instance.risk_${p.risk}`)}</Badge>
        <Icon name={open() ? "chevron-up" : "chevron-down"} size={17} class="muted" />
      </button>
      <Show when={open()}>
        <div class="ins-pair-body">
          <p>{t(`instance.explain_${p.risk}`, names())}</p>
          <Show when={areas().length}>
            <p class="soft">
              {t("instance.areas")} {areas().slice(0, 8).join(", ")}
              {areas().length > 8 ? ` ${t("instance.plusMore", { count: areas().length - 8 })}` : ""}
            </p>
          </Show>
          <div class="row wrap gap-s">
            <Show when={p.risk !== "low"}>
              <Button size="s" icon="power" onClick={() => ops.toggle(props.d, [props.d.item(p.a)!.entry], false)}>
                {t("instance.tryWithout", { name: names().a })}
              </Button>
              <Button size="s" icon="power" onClick={() => ops.toggle(props.d, [props.d.item(p.b)!.entry], false)}>
                {t("instance.tryWithout", { name: names().b })}
              </Button>
            </Show>
            <Button size="s" tone="ghost" icon="code" aria-expanded={code()} onClick={() => void setCode(!code())}>
              {t(code() ? "instance.hideCode" : "instance.showCode")}
            </Button>
          </div>
          <Show when={code()}>
            <div class="ins-code selectable">
              <For each={p.spots.filter((s) => s.methods.length).slice(0, 30)}>
                {(s) => (
                  <div>
                    <b class="mono">{s.o.target}</b>
                    <For each={s.methods}>
                      {(m) => (
                        <div class="ins-code-method">
                          <span class="mono truncate" title={m.method}>
                            {m.method.split("(")[0]}
                          </span>
                          <For each={m.patches}>
                            {(x) => (
                              <span class="badge" data-tone={x.kind === "overwrite" || x.kind === "redirect" ? "warn" : undefined}>
                                {who(x.modId)}: {t(`instance.patch_${x.kind}`)}
                              </span>
                            )}
                          </For>
                        </div>
                      )}
                    </For>
                  </div>
                )}
              </For>
              <Show when={!p.spots.some((s) => s.methods.length)}>
                <span class="muted">{t("instance.sameClassOnly")}</span>
              </Show>
            </div>
          </Show>
        </div>
      </Show>
    </div>
  );
}
