// Another Minecraft version or loader, with a look at the mods before anything changes.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { call } from "../../../api/client";
import type { ContentEntry, LoaderKind, Version as ContentVersion } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { useRaw } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { gameOf, runTask, taskFor } from "../../../lib/state";
import { LOADERS, loaderName } from "../../../shell/loaders";
import { Button, Callout, Checkbox, ErrorNote, Icon, Progress, Select, Skeleton, Switch, toast, toastError } from "../../../ui/kit";
import { Group } from "../../settings/parts";
import { type GameVersion, type LoaderList, run } from "../api";
import { useInst } from "../data";
import { EntryIcon } from "../parts";

type Fate = "fits" | "gone" | "unknown";
interface Checked {
  entry: ContentEntry;
  fate: Fate;
}

export default function Version() {
  const d = useInst();
  const i = d.inst;
  const [mc, setMc] = createSignal(i().mcVersion);
  const [loader, setLoader] = createSignal<LoaderKind | "vanilla">(i().loader?.kind ?? "vanilla");
  const [build, setBuild] = createSignal("");
  const [snapshots, setSnapshots] = createSignal(false);
  const versions = useRaw<GameVersion[]>("versions.list", () => ({}));
  const loaders = useRaw<LoaderList[]>("versions.loaders", () => ({ mcVersion: mc() }));
  const shown = createMemo(() => (versions() ?? []).filter((v) => snapshots() || v.kind === "release" || v.id === mc()));
  const builds = () => loaders()?.find((l) => l.kind === loader());
  // The installed one can be missing from the list, for example when it was withdrawn.
  const buildList = () => {
    const list = builds()?.versions ?? [];
    const now = i().loader?.version;
    return moves() || !now || list.some((v) => v.version === now) ? list : [{ version: now, stable: true }, ...list];
  };
  const available = (k: LoaderKind) => !loaders() || !!loaders()!.find((l) => l.kind === k)?.versions.length;
  const changed = () => mc() !== i().mcVersion || loader() !== (i().loader?.kind ?? "vanilla") || (!!build() && build() !== i().loader?.version);
  const moves = () => mc() !== i().mcVersion || loader() !== (i().loader?.kind ?? "vanilla");

  const [checked, setChecked] = createSignal<Checked[]>([]);
  const [checking, setChecking] = createSignal(0);
  const [off, setOff] = createSignal(true);
  let ticket = 0;
  // Ask each project whether it has something for the new version, a few at a time.
  createEffect(
    on([mc, loader], async ([version, kind]) => {
      const mine = ++ticket;
      setChecked([]);
      setChecking(0);
      if (!moves()) return;
      const entries = (d.content() ?? []).map((c) => c.entry).filter((e) => e.kind === "mod" || e.kind === "datapack");
      const todo = [...entries];
      setChecking(entries.length);
      const names = kind === "quilt" ? ["quilt", "fabric"] : kind === "vanilla" ? [] : [kind];
      const work = async () => {
        for (let e = todo.shift(); e && mine === ticket; e = todo.shift()) {
          const entry = e;
          let fate: Fate = "unknown";
          if (kind === "vanilla" && entry.kind === "mod") fate = "gone";
          else if (entry.origin)
            fate = await call("content.versions", {
              provider: entry.origin.provider,
              projectId: entry.origin.projectId,
              gameVersions: [version],
              loaders: entry.kind === "mod" ? names : ["datapack"],
            }).then(
              (r) => (r.versions.some((v: ContentVersion) => v.gameVersions.includes(version)) ? "fits" : "gone"),
              () => "unknown",
            );
          if (mine === ticket) setChecked((l) => [...l, { entry, fate }]);
        }
      };
      await Promise.all(Array.from({ length: 6 }, work));
    }, { defer: true }),
  );
  const of = (f: Fate) => checked().filter((c) => c.fate === f).sort((a, b) => a.entry.name.localeCompare(b.entry.name));
  const waiting = () => checked().length < checking();
  const [working, setWorking] = createSignal(false);

  const apply = async () => {
    const stay = of("gone").map((c) => c.entry.path);
    const move = of("fits").length > 0;
    setWorking(true);
    try {
      await run("game.changeVersion", {
        instance: d.id,
        mcVersion: mc(),
        ...(loader() === "vanilla" ? (i().loader ? { removeLoader: true } : {}) : { loader: { kind: loader(), ...(build() ? { version: build() } : {}) } }),
      });
      // The mods follow: what has a file for the new version moves, the rest is switched off.
      if (off() && stay.length) await call("content.toggle", { instance: d.id, paths: stay, enabled: false });
      if (move) await runTask("content.update", { instance: d.id, paths: [] });
      setBuild("");
      toast({ tone: "ok", title: t("instance.versionChanged", { version: `${loaderName(loader() === "vanilla" ? null : loader())} ${mc()}` }), action: { label: t("instance.seeMods"), run: () => navigate(d.at("content")) } });
    } catch (e) {
      toastError(e);
    } finally {
      setWorking(false);
    }
  };

  return (
    <>
      <Group title={t("instance.versionNow")} bare>
        <div class="card ins-now-version" data-pad>
          <Icon name="box" size={28} />
          <div class="grow">
            <b>Minecraft {i().mcVersion}</b>
            <div class="muted">
              {loaderName(i().loader?.kind)} {i().loader?.version}
            </div>
          </div>
        </div>
      </Group>
      <Group title={t("instance.changeVersionTitle")} hint={t("instance.changeVersionHint")} bare>
        <div class="card col gap-l" data-pad>
          <Show when={versions.error()}>
            <ErrorNote error={versions.error()} retry={versions.refetch} />
          </Show>
          <div class="ins-version-pick">
            <div class="label">
              <span>Minecraft</span>
              <Show when={versions()} fallback={<Skeleton h="38px" r="12px" />}>
                <Select searchable value={mc()} label="Minecraft" onChange={(v) => (setMc(v), setBuild(""))} options={shown().map((v) => ({ value: v.id, label: v.id, hint: v.id === i().mcVersion ? t("instance.current") : v.kind === "release" ? "" : t("instance.snapshot") }))} />
              </Show>
              <label class="row gap-s">
                <Switch checked={snapshots()} onChange={setSnapshots} label={t("instance.showSnapshots")} />
                <span class="soft">{t("instance.showSnapshots")}</span>
              </label>
            </div>
            <div class="label">
              <span>{t("instance.loader")}</span>
              <Select
                value={loader()}
                label={t("instance.loader")}
                onChange={(v) => (setLoader(v), setBuild(""))}
                options={[
                  { value: "vanilla" as const, label: t("shell.vanilla"), hint: t("instance.noMods") },
                  ...LOADERS.filter((l) => available(l.id) || l.id === loader()).map((l) => ({ value: l.id as LoaderKind, label: l.name, hint: available(l.id) ? "" : t("instance.notYet") })),
                  ...(loader() === "optifine" ? [{ value: "optifine" as const, label: "OptiFine" }] : []),
                ]}
              />
              <Show when={loader() !== "vanilla" && builds()?.versions.length}>
                <Select
                  value={build() || (moves() ? (builds()!.recommended ?? builds()!.versions[0]!.version) : (i().loader?.version ?? ""))}
                  label={t("instance.loaderVersion")}
                  onChange={setBuild}
                  options={buildList().slice(0, 200).map((v) => ({ value: v.version, label: v.version, hint: v.version === builds()!.recommended ? t("instance.recommended") : v.stable ? "" : "beta" }))}
                />
              </Show>
            </div>
          </div>
          <Show when={moves() && loader() !== "vanilla" && loaders() && !available(loader() as LoaderKind)}>
            <Callout tone="warn">{t("instance.loaderNotYet", { loader: loaderName(loader()), version: mc() })}</Callout>
          </Show>
          <Show when={moves() && checking()}>
            <div class="col">
              <div class="row between">
                <b>{t("instance.yourMods")}</b>
                <Show when={waiting()}>
                  <span class="muted num">
                    {checked().length} / {checking()}
                  </span>
                </Show>
              </div>
              <Show when={waiting()}>
                <Progress value={checked().length / checking()} label={t("instance.checkingFit")} />
              </Show>
              <div class="ins-fates">
                <Fates title={t("instance.fateFits", { count: of("fits").length })} tone="ok" list={of("fits")} />
                <Fates title={t("instance.fateGone", { count: of("gone").length })} tone="danger" list={of("gone")} />
                <Fates title={t("instance.fateUnknown", { count: of("unknown").length })} list={of("unknown")} />
              </div>
              <Show when={!waiting() && of("gone").length}>
                <button type="button" class="row gap-s" onClick={() => setOff(!off())}>
                  <Checkbox checked={off()} onChange={(v) => setOff(v)} label={t("instance.switchOffGone")} />
                  <span>{t("instance.switchOffGone")}</span>
                </button>
              </Show>
            </div>
          </Show>
          <Show when={changed()}>
            <p class="muted">{t("instance.worldsWarn")}</p>
          </Show>
          <div>
            <Button tone="primary" icon="arrow-right" busy={working()} disabled={!changed() || (moves() && waiting()) || !!gameOf(d.id) || (!working() && !!taskFor(d.id)) || (loader() !== "vanilla" && !available(loader() as LoaderKind))} onClick={() => void apply()}>
              {changed() ? t("instance.changeTo", { version: `${loaderName(loader() === "vanilla" ? null : loader())} ${mc()}` }) : t("instance.pickOther")}
            </Button>
          </div>
        </div>
      </Group>
    </>
  );

  function Fates(p: { title: string; tone?: "ok" | "danger"; list: Checked[] }) {
    return (
      <Show when={p.list.length}>
        <div>
          <div class="row gap-s">
            <span class="dot" data-tone={p.tone} />
            <b>{p.title}</b>
          </div>
          <div class="ins-fate-list">
            <For each={p.list}>
              {(c) => (
                <span class="row gap-s">
                  <EntryIcon url={d.item(c.entry.path)?.iconUrl} name={c.entry.name} size={22} />
                  <span class="truncate">{c.entry.name}</span>
                </span>
              )}
            </For>
          </div>
        </div>
      </Show>
    );
  }
}
