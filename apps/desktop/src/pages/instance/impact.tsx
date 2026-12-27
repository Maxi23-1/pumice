// What the worlds of an instance would lose without some mods. Shown before removing or switching
// off, and filled in while the dialog is already open.
import { createMemo, createSignal, For, Match, Show, Switch } from "solid-js";
import { call } from "../../api/client";
import type { Affected, ContentEntry, Place, WorldImpact, WorldImpactReport } from "../../api/types";
import { num, t } from "../../lib/i18n";
import { runTask } from "../../lib/state";
import { Button, Icon, Spinner, toastError } from "../../ui/kit";
import type { InstData } from "./data";

export interface Impact {
  state: () => "none" | "looking" | "failed" | "done";
  report: () => WorldImpactReport | undefined;
  names: () => Map<string, string>;
  mods: ContentEntry[];
  lost: () => boolean;
  /** Something to say before going on: a loss, or an answer that is still missing. */
  worth: () => boolean;
  /** Wait for the answer, but not for long. */
  settle: (ms: number) => Promise<void>;
}

export function lookAtWorlds(d: InstData, mods: ContentEntry[]): Impact {
  const [state, setState] = createSignal<ReturnType<Impact["state"]>>(mods.length ? "looking" : "none");
  const [report, setReport] = createSignal<WorldImpactReport>();
  const [names, setNames] = createSignal(new Map<string, string>());
  const done = (async () => {
    if (!mods.length) return;
    try {
      const worlds = await call("worlds.list", { instance: d.id });
      if (!worlds.length) return void setState("none");
      setNames(new Map(worlds.map((w) => [w.folder, w.name])));
      setReport(await runTask("worlds.impact", { instance: d.id, paths: mods.map((m) => m.path) }));
      setState("done");
    } catch (e) {
      console.warn("worlds.impact", e);
      setState("failed");
    }
  })();
  const lost = () => !!report()?.worlds.length;
  return {
    state,
    report,
    names,
    mods,
    lost,
    worth: () => state() === "looking" || lost(),
    settle: (ms) => Promise.race([done, new Promise<void>((r) => setTimeout(r, ms))]),
  };
}

/** `create:cogwheel` as people call it. */
export const thing = (id: string) => {
  const s = id.slice(id.indexOf(":") + 1).split("/").pop()!.replace(/_/g, " ");
  return s.charAt(0).toUpperCase() + s.slice(1);
};
const place = (p: Place) => t("instance.placeAt", { x: num(p.x), z: num(p.z), dim: p.dimension === "minecraft:overworld" ? "" : ` (${thing(p.dimension)})` });

export function ImpactNote(props: { d: InstData; impact: Impact }) {
  const [saved, setSaved] = createSignal(false);
  const worlds = () => props.impact.report()?.worlds ?? [];
  const name = (w: WorldImpact) => props.impact.names().get(w.folder) ?? w.folder;
  const who = () => (props.impact.mods.length === 1 ? props.impact.mods[0]!.name : undefined);
  const backup = async () => {
    try {
      await Promise.all(
        worlds().map((w) => runTask("worlds.backup", { instance: props.d.id, world: w.folder, label: t("instance.backupLabel", { name: who() ?? t("instance.someMods") }) })),
      );
      setSaved(true);
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <Switch>
      <Match when={props.impact.state() === "looking"}>
        <p class="row gap-s muted ins-impact-quiet" role="status">
          <Spinner size={16} />
          {t("instance.impactLooking")}
        </p>
      </Match>
      <Match when={props.impact.state() === "failed"}>
        <p class="row gap-s muted ins-impact-quiet">
          <Icon name="circle-help" size={17} />
          {t("instance.impactFailed")}
        </p>
      </Match>
      <Match when={props.impact.state() === "done" && !worlds().length}>
        <p class="row gap-s muted ins-impact-quiet" role="status">
          <Icon name="circle-check" size={17} style={{ color: "var(--p-ok)" }} />
          {t(props.impact.report()!.unknown.length ? "instance.impactOld" : "instance.impactNone")}
        </p>
      </Match>
      <Match when={worlds().length}>
        <div class="ins-impact" role="alert">
          <div class="row gap-s">
            <Icon name="globe" />
            <b>{t("instance.impactTitle", { count: worlds().length })}</b>
          </div>
          <For each={worlds().slice(0, 3)}>{(w) => <WorldLoss w={w} world={name(w)} mod={who()} />}</For>
          <Show when={worlds().length > 3}>
            <span class="muted">{t("instance.moreWorlds", { count: worlds().length - 3 })}</span>
          </Show>
          <Button icon={saved() ? "check" : "archive"} disabled={saved()} onClick={backup}>
            {t(saved() ? "instance.backedUp" : "instance.backupFirst", { count: worlds().length })}
          </Button>
        </div>
      </Match>
    </Switch>
  );
}

function WorldLoss(props: { w: WorldImpact; world: string; mod?: string }) {
  const [open, setOpen] = createSignal(false);
  const lines = createMemo(() => {
    const { w, world } = props;
    const mod = props.mod ?? t("instance.theseMods");
    const out: string[] = [];
    if (w.blocks.length) out.push(t("instance.loseBlocks", { mod, count: w.chunks, world }));
    if (w.dimensions.length) out.push(t("instance.loseDimensions", { list: w.dimensions.map(thing).join(", "), world, count: w.dimensions.length }));
    if (w.items.length) out.push(w.players ? t("instance.loseItemsPlayers", { count: w.players, world }) : t("instance.loseItems", { world }));
    if (w.entities.length) out.push(t("instance.loseEntities", { world, list: w.entities.slice(0, 3).map((e) => thing(e.id)).join(", ") }));
    if (w.biomes.length) out.push(t("instance.loseBiomes", { world }));
    return out;
  });
  const top = (l: Affected[]) => l.slice(0, 6);
  return (
    <div class="col gap-s">
      <For each={lines()}>{(l) => <p>{l}</p>}</For>
      <Show when={top([...props.w.blocks, ...props.w.items]).length}>
        <div class="row wrap gap-s">
          <For each={top(props.w.blocks.length ? props.w.blocks : props.w.items)}>
            {(a) => (
              <span class="badge">
                {thing(a.id)} <span class="muted num">{num(a.count)}</span>
              </span>
            )}
          </For>
        </div>
      </Show>
      <Show when={props.w.places.length}>
        <Show
          when={open()}
          fallback={
            <button type="button" class="ins-link" onClick={() => setOpen(true)}>
              {t("instance.showPlaces")}
            </button>
          }
        >
          <div class="soft num selectable">{props.w.places.slice(0, 6).map(place).join("  ·  ")}</div>
        </Show>
      </Show>
    </div>
  );
}
