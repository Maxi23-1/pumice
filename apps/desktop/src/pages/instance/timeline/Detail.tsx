// The side of the timeline that explains one point, or the difference between two.
import { createMemo, createSignal, For, Match, Show, Switch } from "solid-js";
import type { Timeline, TimelineDiff, TimelineEntry } from "../../../api/types";
import { duration, num, t } from "../../../lib/i18n";
import { type Query, useQuery } from "../../../lib/query";
import { setQuery } from "../../../lib/router";
import { Badge, Button, Callout, Checkbox, Dialog, Empty, ErrorNote, Icon, MenuButton, Segmented, Skeleton } from "../../../ui/kit";
import { type InstData, useInst } from "../data";
import { goBack, nameOf, pointMenu, restore, running, undoLast } from "./actions";
import { DiffView, type Part, partsOf } from "./Diff";
import { isAbout, moment, say, sentence, titleOf } from "./model";

export function useDiff(d: InstData, sides: () => { from: string; to: string } | undefined) {
  const q = useQuery("timeline.diff", () => (sides() ? { instance: d.id, ...sides()! } : undefined), {
    on: (e) => sides()?.to === "current" && ((e.type === "contentChanged" && e.instance === d.id) || isAbout(e, "timeline", d.id)),
  });
  // An answer about other points must not appear under this title.
  const value = () => {
    const v = q();
    const s = sides();
    return v && s && v.from === s.from && v.to === s.to ? v : undefined;
  };
  return Object.assign(value, { error: q.error, refetch: q.refetch }) as Pick<Query<TimelineDiff>, "error" | "refetch"> & (() => TimelineDiff | undefined);
}

export function Detail(props: { tl: Timeline; byId: Map<string, TimelineEntry>; id: string; vs: string }) {
  const entry = () => props.byId.get(props.id);
  const other = () => props.byId.get(props.vs);
  return (
    <Switch fallback={<Now {...props} />}>
      <Match when={entry() && other()}>
        <Compare a={entry()!} b={other()!} byId={props.byId} />
      </Match>
      <Match when={entry()}>
        <Point {...props} e={entry()!} />
      </Match>
    </Switch>
  );
}

const Back = () => <Button class="tl-back" tone="ghost" size="s" icon="arrow-left" onClick={() => setQuery({ p: null, vs: null })}>{t("timeline.title")}</Button>;

function DiffBox(props: { diff: ReturnType<typeof useDiff>; none: string; onTake?: (p: Part) => unknown; takeTip?: string }) {
  const empty = (x: TimelineDiff) => !x.items.length && !x.files.length && !x.setup.length;
  return (
    <Show when={!props.diff.error()} fallback={<ErrorNote error={props.diff.error()} retry={props.diff.refetch} />}>
      <Show
        when={props.diff()}
        fallback={
          <div class="col" style={{ "margin-top": "14px" }}>
            <Skeleton h="44px" r="12px" />
            <Skeleton h="44px" r="12px" />
            <Skeleton h="44px" r="12px" />
          </div>
        }
      >
        {(x) => (
          <Show when={!empty(x())} fallback={<p class="tl-none muted">{props.none}</p>}>
            <DiffView diff={x()} onTake={props.onTake} takeTip={props.takeTip} />
          </Show>
        )}
      </Show>
    </Show>
  );
}

/** The present, with whatever has not been recorded yet. */
function Now(props: { tl: Timeline; byId: Map<string, TimelineEntry> }) {
  const d = useInst();
  const head = () => (props.tl.head ? props.byId.get(props.tl.head) : undefined);
  const diff = useDiff(d, () => (props.tl.pending && props.tl.head ? { from: props.tl.head, to: "current" } : undefined));
  return (
    <>
      <header class="tl-head">
        <Back />
        <h2>{t("timeline.now")}</h2>
        <p class="soft">{props.tl.pending ? t("timeline.sinceLast", { when: head() ? moment(head()!.at) : "" }) : t("timeline.allSaved")}</p>
        <Show when={props.tl.pending}>
          <div class="row">
            <Button tone="soft" icon="undo-2" disabled={running(d)} onClick={() => undoLast(d)}>
              {t("timeline.undoThese")}
            </Button>
          </div>
        </Show>
      </header>
      <Show when={props.tl.pending} fallback={<Empty icon="circle-check" title={t("timeline.upToDate")}>{t("timeline.upToDateBody")}</Empty>}>
        <DiffBox diff={diff} none={t("timeline.sameFiles")} takeTip={t("timeline.takeOne")} onTake={running(d) ? undefined : (p) => restore(d, props.tl.head!, { only: p.only, title: t("timeline.tookBack", { name: p.name }) })} />
      </Show>
    </>
  );
}

function Point(props: { tl: Timeline; byId: Map<string, TimelineEntry>; id: string; vs: string; e: TimelineEntry }) {
  const d = useInst();
  const [choose, setChoose] = createSignal(false);
  const e = () => props.e;
  const present = () => props.tl.head === e().id && !props.tl.pending;
  const since = () => !e().parent || !props.byId.has(e().parent!) || (props.vs === "now" && !present());
  const diff = useDiff(d, () => (since() ? { from: e().id, to: "current" } : { from: e().parent!, to: e().id }));
  const only = createMemo(() => !e().parent || !props.byId.has(e().parent!));
  const take = (p: Part) => restore(d, since() ? e().id : e().parent!, { only: p.only, title: t(since() ? "timeline.broughtBack" : "timeline.tookBack", { name: p.name }) });
  return (
    <>
      <header class="tl-head">
        <Back />
        <div class="row gap-s">
          <h2 class="grow">{e().label ?? moment(e().at)}</h2>
          <MenuButton tone="ghost" icon="ellipsis" tip={t("common.more")} items={() => pointMenu(d, props.tl, e(), { choose: () => setChoose(true) })} />
        </div>
        <p class="soft">
          <Show when={e().label}>{moment(e().at)} · </Show>
          {titleOf({ ...e(), label: null }, props.byId) === say(e().reason) ? "" : `${say(e().reason)}`}
        </p>
        <Facts e={e()} />
        <Show
          when={!present()}
          fallback={
            <div class="tl-present">
              <Icon name="map-pin" /> {t("timeline.thisIsNow")}
            </div>
          }
        >
          <div class="row wrap gap-s">
            <Button tone="soft" icon="history" disabled={running(d)} onClick={() => goBack(d, e())}>
              {t("timeline.goBack")}
            </Button>
            <Button icon="list-filter" disabled={running(d)} onClick={() => setChoose(true)}>
              {t("timeline.chooseParts")}
            </Button>
          </div>
          <Show when={running(d)}>
            <span class="hint">{t("timeline.closeGame")}</span>
          </Show>
        </Show>
      </header>
      <Show when={!only() && !present()}>
        <Segmented
          label={t("timeline.whichChanges")}
          value={since() ? "now" : "here"}
          onChange={(v) => setQuery({ vs: v === "now" ? "now" : null })}
          options={[
            { value: "here", label: t("timeline.changedHere") },
            { value: "now", label: t("timeline.changedSince") },
          ]}
        />
      </Show>
      <Show when={!only() || !present()} fallback={<p class="tl-none muted">{t("timeline.firstBody")}</p>}>
        <DiffBox
          diff={diff}
          none={t(since() ? "timeline.sameAsNow" : "timeline.sameFiles")}
          takeTip={t(since() ? "timeline.bringOne" : "timeline.takeOne")}
          onTake={running(d) ? undefined : take}
        />
      </Show>
      <Show when={choose()}>
        <Choose e={e()} onClose={() => setChoose(false)} />
      </Show>
    </>
  );
}

function Facts(props: { e: TimelineEntry }) {
  const e = () => props.e;
  const good = () => e().outcomes.filter((o) => o.result === "worked");
  const bad = () => e().outcomes.filter((o) => o.result === "crashed");
  const secs = () => good().reduce((n, o) => n + o.playSecs, 0);
  const fps = () => {
    const l = good().flatMap((o) => (o.fpsAvg ? [o.fpsAvg] : []));
    return l.length ? l.reduce((a, b) => a + b, 0) / l.length : undefined;
  };
  return (
    <Show when={good().length || bad().length || e().pinned || e().worlds.length}>
      <div class="row wrap gap-s">
        <Show when={good().length}>
          <Badge tone="ok" icon="circle-check">
            {t("timeline.ranWell", { count: good().length })}
          </Badge>
        </Show>
        <Show when={bad().length}>
          <Badge tone="danger" icon="bug">
            {t("timeline.crashedTimes", { count: bad().length })}
          </Badge>
        </Show>
        <Show when={secs() > 60}>
          <Badge icon="clock">{duration(secs())}</Badge>
        </Show>
        <Show when={fps()}>{(f) => <Badge icon="gauge">{t("timeline.fps", { n: num(f()) })}</Badge>}</Show>
        <Show when={e().pinned}>
          <Badge icon="pin">{t("timeline.pinned")}</Badge>
        </Show>
        <Show when={e().worlds.length}>
          <Badge icon="globe">{t("timeline.withWorlds", { count: e().worlds.length })}</Badge>
        </Show>
      </div>
    </Show>
  );
}

function Compare(props: { a: TimelineEntry; b: TimelineEntry; byId: Map<string, TimelineEntry> }) {
  const d = useInst();
  const pair = createMemo(() => (props.a.at <= props.b.at ? [props.a, props.b] : [props.b, props.a]) as [TimelineEntry, TimelineEntry]);
  const diff = useDiff(d, () => ({ from: pair()[0].id, to: pair()[1].id }));
  return (
    <>
      <header class="tl-head">
        <Back />
        <div class="row gap-s">
          <h2 class="grow">{t("timeline.comparing")}</h2>
          <Button tone="ghost" icon="x" tip={t("timeline.stopComparing")} onClick={() => setQuery({ vs: null })} />
        </div>
        <div class="tl-pair">
          <span class="muted">{t("timeline.from")}</span>
          <b>{nameOf(pair()[0])}</b>
          <span class="muted">{t("timeline.to")}</span>
          <b>{nameOf(pair()[1])}</b>
        </div>
        <Show when={diff()?.changes.headline?.length}>
          <p class="soft">{sentence(diff()!.changes)}</p>
        </Show>
      </header>
      <DiffBox diff={diff} none={t("timeline.sameFiles")} />
    </>
  );
}

/** Bring back only some things from a point. */
function Choose(props: { e: TimelineEntry; onClose: () => void }) {
  const d = useInst();
  const diff = useDiff(d, () => ({ from: props.e.id, to: "current" }));
  const [picked, setPicked] = createSignal<ReadonlySet<string>>(new Set());
  const [worlds, setWorlds] = createSignal<ReadonlySet<string>>(new Set());
  const flip = (set: typeof setPicked) => (ids: string[], on: boolean) =>
    set((s) => {
      const n = new Set(s);
      for (const i of ids) on ? n.add(i) : n.delete(i);
      return n;
    });
  const parts = () => (diff() ? partsOf(diff()!) : []);
  const count = () => picked().size + worlds().size;
  const go = async () => {
    const only = [...parts().filter((p) => picked().has(p.id)).flatMap((p) => p.only), ...[...worlds()].map((w) => `saves/${w}`)];
    if (await restore(d, props.e.id, { only, title: t("timeline.partDone", { when: nameOf(props.e) }) })) props.onClose();
  };
  return (
    <Dialog
      open
      width={600}
      title={t("timeline.chooseTitle", { when: nameOf(props.e) })}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="history" disabled={!count()} onClick={go}>
            {count() ? t("timeline.bringBack", { count: count() }) : t("timeline.bringBackNone")}
          </Button>
        </>
      }
    >
      <p class="soft">{t("timeline.chooseBody")}</p>
      <Show when={!diff.error()} fallback={<ErrorNote error={diff.error()} retry={diff.refetch} />}>
        <Show when={diff()} fallback={<Skeleton h="180px" r="12px" />}>
          {(x) => (
            <Show when={parts().length} fallback={<Show when={!props.e.worlds.length}><p class="tl-none muted">{t("timeline.sameAsNow")}</p></Show>}>
              <DiffView diff={x()} picked={picked()} onPick={flip(setPicked)} />
            </Show>
          )}
        </Show>
      </Show>
      <Show when={props.e.worlds.length}>
        <section class="tl-group">
          <header>
            <h4>{t("timeline.worlds")}</h4>
          </header>
          <Callout tone="warn">{t("timeline.worldsWarn")}</Callout>
          <For each={props.e.worlds}>
            {(w) => {
              const set = () => flip(setWorlds)([w], !worlds().has(w));
              return (
                <div class="tl-change" data-pick="" onClick={set}>
                  <Checkbox checked={worlds().has(w)} onChange={set} label={w} />
                  <span class="grow truncate">{w}</span>
                </div>
              );
            }}
          </For>
        </section>
      </Show>
    </Dialog>
  );
}
