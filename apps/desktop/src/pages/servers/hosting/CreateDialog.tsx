// Making a server in two or three small steps. Everything has a good answer already, except the
// licence of Mojang: that one only the user can accept.
import { createEffect, createMemo, createSignal, For, Match, on, Show, Switch } from "solid-js";
import { call } from "../../../api/client";
import type { Instance, Software, WorldInfo } from "../../../api/types";
import { openExternal } from "../../../lib/files";
import { ago, num, t } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { instances, instancesLoaded } from "../../../lib/state";
import { loaderName } from "../../../shell/loaders";
import { Block, BLOCK_NAMES, InstanceIcon } from "../../../ui/art";
import { Button, Callout, Checkbox, Dialog, Empty, ErrorNote, Icon, type IconName, SearchField, Skeleton, TextField } from "../../../ui/kit";
import { cleanName, WorldIcon } from "../../worlds/shared";
import type { Purpose } from "./create";
import { MemoryField } from "./memory";
import { ModsPreview } from "./mods";
import { hasMods, serverPath, softwareName, softwareOf } from "./shared";
import { BuildSelect, PortSelect, SoftwareSelect, VersionSelect } from "./version";

const EULA = "https://aka.ms/MinecraftEULA";
const PURPOSES: [Purpose, IconName][] = [
  ["friends", "users"],
  ["plugins", "blocks"],
  ["modded", "puzzle"],
  ["world", "globe"],
  ["plain", "box"],
];
type Step = "what" | "from" | "details";

export default function CreateDialog(props: { purpose?: Purpose; close: () => void }) {
  const [step, setStep] = createSignal<Step>(props.purpose === "world" || props.purpose === "modded" ? "from" : "what");
  const [purpose, setPurpose] = createSignal<Purpose>(props.purpose ?? "friends");
  const [source, setSource] = createSignal<Instance>();
  const [world, setWorld] = createSignal<WorldInfo>();
  const [name, setName] = createSignal("");
  const [block, setBlock] = createSignal(BLOCK_NAMES[Math.floor(Math.random() * BLOCK_NAMES.length)]!);
  const [chosen, setChosen] = createSignal<Software | "">("");
  const [version, setVersion] = createSignal<string>();
  const [mb, setMb] = createSignal<number>();
  const [mods, setMods] = createSignal(0);
  const [port, setPort] = createSignal<number>();
  const [badPort, setBadPort] = createSignal(false);
  const [build, setBuild] = createSignal<string>();
  /** What the user decided differently than Pumice about single mods. */
  const [wishes, setWishes] = createSignal<Record<string, boolean>>({});
  const [eula, setEula] = createSignal(false);
  const [error, setError] = createSignal<unknown>();

  const steps = (): Step[] => (purpose() === "modded" || purpose() === "world" ? ["what", "from", "details"] : ["what", "details"]);
  /** The instance whose mods come along. A world with modded blocks needs the mods it was played with. */
  const matching = () => (softwareOf(source()) ? source() : undefined);
  const natural = (): Software => matching() ? softwareOf(source())! : purpose() === "plain" || purpose() === "world" ? "vanilla" : purpose() === "modded" ? "fabric" : "paper";
  const software = (): Software => chosen() || natural();
  /** An instance decides the version: other versions of the game cannot join with its mods. */
  const fixed = () => !!matching() && !chosen();
  const placeholder = () => (world() ? cleanName(world()!.name) : source() ? t("hosting.nameLike", { name: source()!.name }) : t("hosting.nameDefault"));

  const pickPurpose = (p: Purpose) => {
    setPurpose(p);
    setSource();
    setWorld();
    setChosen("");
    setVersion();
    setMb();
    setMods(0);
    setWishes({});
    setStep(p === "modded" || p === "world" ? "from" : "details");
  };
  const pickSource = (i: Instance | undefined, w?: WorldInfo) => {
    setSource(i);
    setWorld(w);
    setVersion(w?.version && !softwareOf(i) ? w.version : i?.mcVersion);
    setMods(0);
    setWishes({});
    if (softwareOf(i)) call("content.list", { instance: i!.id }).then((l) => source() === i && setMods(l.filter((e) => e.entry.kind === "mod" && e.entry.enabled).length), () => {});
    setStep("details");
  };

  const create = async () => {
    setError();
    try {
      const info = await call("hosting.create", {
        name: name().trim() || placeholder(),
        acceptEula: eula(),
        ...(matching() ? { fromInstance: source()!.id } : {}),
        ...(world() ? { world: { instance: world()!.instance, world: world()!.folder } } : {}),
        ...(fixed() ? {} : { software: software(), mcVersion: version() }),
        ...(mb() ? { memoryMb: mb() } : {}),
        ...(port() ? { port: port() } : {}),
        ...(build() ? { build: build() } : {}),
        ...(Object.keys(wishes()).length ? { mods: wishes() } : {}),
      });
      await call("hosting.update", { server: info.subject!, icon: `block:${block()}` });
      props.close();
      navigate(serverPath(info.subject!));
    } catch (e) {
      setError(e);
    }
  };

  const title = () => (step() === "what" ? t("hosting.createTitle") : step() === "from" ? t(purpose() === "world" ? "hosting.whichWorld" : "hosting.whichInstance") : t("hosting.detailsTitle"));
  const back = () => setStep(steps()[steps().indexOf(step()) - 1]!);
  return (
    <Dialog
      open
      width={680}
      title={title()}
      onClose={props.close}
      footer={
        <>
          <span class="hst-steps" aria-hidden="true">
            <For each={steps()}>{(x) => <i data-on={x === step() ? "" : undefined} />}</For>
          </span>
          <Show when={step() !== "what"} fallback={<Button onClick={props.close}>{t("common.cancel")}</Button>}>
            <Button icon="arrow-left" onClick={() => void back()}>
              {t("common.back")}
            </Button>
          </Show>
          <Show when={step() === "details"}>
            <Button tone="primary" icon="plus" disabled={!eula() || badPort() || (!fixed() && !version())} onClick={create}>
              {t("hosting.createNow")}
            </Button>
          </Show>
        </>
      }
    >
      <Switch>
        <Match when={step() === "what"}>
          <div class="hst-purposes">
            <For each={PURPOSES}>
              {([id, icon]) => (
                <button type="button" onClick={() => pickPurpose(id)}>
                  <Icon name={icon} size={26} />
                  <span class="grow">
                    <b>{t(`hosting.for_${id}`)}</b>
                    <span>{t(`hosting.for_${id}Hint`)}</span>
                  </span>
                  <Icon name="chevron-right" />
                </button>
              )}
            </For>
          </div>
        </Match>
        <Match when={step() === "from" && purpose() === "modded"}>
          <FromInstance onPick={pickSource} />
        </Match>
        <Match when={step() === "from"}>
          <FromWorld onPick={(w) => pickSource(instances().find((i) => i.id === w.instance), w)} />
        </Match>
        <Match when={step() === "details"}>
          <div class="col hst-details">
            <div class="row hst-look">
              <div class="hst-look-art">
                <Block name={block()} seed={name() || block()} size={88} />
              </div>
              <div class="grow col">
                <label class="label">
                  <span>{t("hosting.name")}</span>
                  <TextField value={name()} onInput={setName} placeholder={placeholder()} maxLength={64} autofocus />
                </label>
                <Blocks value={block()} onChange={setBlock} />
              </div>
            </div>
            <Show
              when={!fixed()}
              fallback={
                <Callout tone="ok" icon="puzzle" title={t("hosting.likeTitle", { software: softwareName(software()), version: source()!.mcVersion })}>
                  {t(world() ? "hosting.likeWorld" : "hosting.likeBody", { name: source()!.name, count: mods() })}
                </Callout>
              }
            >
              <div class="label">
                <span>{t("hosting.software")}</span>
                <SoftwareSelect value={software()} onChange={(x) => setChosen(matching() && x === natural() ? "" : x)} />
              </div>
              <div class="label">
                <span>{t("hosting.version")}</span>
                <VersionSelect software={software()} value={version()} onChange={setVersion} />
                <Show when={!world() && !source()}>
                  <span class="hint">{t("hosting.versionHint")}</span>
                </Show>
              </div>
            </Show>
            <Show when={fixed()}>
              <div class="label">
                <span>{t("hosting.software")}</span>
                <SoftwareSelect value={software()} note={t("hosting.sameAs", { name: source()!.name })} onChange={(x) => setChosen(x === natural() ? "" : x)} />
              </div>
            </Show>
            <Show when={matching() && hasMods(software())}>
              <ModsPreview instance={source()!.id} software={software()} wishes={wishes()} onChange={setWishes} />
            </Show>
            <div class="hst-two">
              <div class="label">
                <span>{t("hosting.build")}</span>
                <BuildSelect software={software()} version={fixed() ? source()!.mcVersion : version()} value={build()} onChange={setBuild} />
              </div>
              <div class="label">
                <span>{t("hosting.port")}</span>
                <PortSelect value={port()} onChange={setPort} onBad={setBadPort} />
              </div>
            </div>
            <div class="label">
              <span>{t("hosting.memory")}</span>
              <MemoryField value={mb()} software={software()} mods={mods()} onInput={setMb} />
            </div>
            <div class="hst-eula" data-on={eula() ? "" : undefined}>
              <Checkbox checked={eula()} onChange={setEula} label={t("hosting.eulaAccept")} />
              <div class="grow">
                <b onClick={() => setEula(!eula())}>{t("hosting.eulaAccept")}</b>
                <span class="muted">{t("hosting.eulaHint")}</span>
              </div>
              <Button size="s" iconEnd="external-link" onClick={() => openExternal(EULA)}>
                {t("hosting.eulaRead")}
              </Button>
            </div>
            <Show when={error()}>
              <ErrorNote error={error()} />
            </Show>
          </div>
        </Match>
      </Switch>
    </Dialog>
  );
}

export function Blocks(props: { value: string; onChange: (b: string) => void }) {
  return (
    <div class="hst-blocks" role="radiogroup" aria-label={t("hosting.look")}>
      <For each={BLOCK_NAMES}>
        {(b, i) => (
          <button type="button" role="radio" aria-checked={b === props.value} aria-label={t("hosting.lookN", { n: i() + 1 })} onClick={() => props.onChange(b)}>
            <Block name={b} size={28} />
          </button>
        )}
      </For>
    </div>
  );
}

function FromInstance(props: { onPick: (i: Instance | undefined) => void }) {
  const [text, setText] = createSignal("");
  const all = createMemo(() => instances().filter(softwareOf));
  const shown = () => all().filter((i) => `${i.name} ${i.mcVersion} ${loaderName(i.loader?.kind)}`.toLowerCase().includes(text().trim().toLowerCase()));
  return (
    <Show
      when={all().length}
      fallback={
        <Empty icon="puzzle" title={t("hosting.noModded")} actions={<Button onClick={() => props.onPick(undefined)}>{t("hosting.emptyModded")}</Button>}>
          {t("hosting.noModdedBody")}
        </Empty>
      }
    >
      <div class="col">
        <p class="soft">{t("hosting.fromHint")}</p>
        <Show when={all().length > 6}>
          <SearchField value={text()} onInput={setText} placeholder={t("common.search")} />
        </Show>
        <div class="list hst-pick">
          <For each={shown()} fallback={<Empty icon="search" title={t("common.noResults")} />}>
            {(i) => (
              <button type="button" class="list-row" data-hover onClick={() => props.onPick(i)}>
                <InstanceIcon instance={i} size={40} />
                <span class="grow">
                  <b class="truncate">{i.name}</b>
                  <span class="muted truncate">
                    {loaderName(i.loader?.kind)} {i.mcVersion}
                  </span>
                </span>
                <Icon name="chevron-right" />
              </button>
            )}
          </For>
        </div>
        <Button tone="ghost" size="s" style={{ "align-self": "flex-start" }} onClick={() => props.onPick(undefined)}>
          {t("hosting.emptyModded")}
        </Button>
      </div>
    </Show>
  );
}

function FromWorld(props: { onPick: (w: WorldInfo) => void }) {
  const [text, setText] = createSignal("");
  const [worlds, setWorlds] = createSignal<WorldInfo[]>();
  const [error, setError] = createSignal<unknown>();
  const ids = createMemo(() => instances().filter((i) => (i.game ?? "java") === "java").map((i) => i.id).join("\n"));
  const load = async (from: string) => {
    setError();
    const all = await Promise.allSettled(from.split("\n").filter(Boolean).map((instance) => call("worlds.list", { instance })));
    if (from !== ids()) return;
    const good = all.flatMap((r) => (r.status === "fulfilled" ? r.value : []));
    // An instance that cannot be read hides only its own worlds. Nothing at all is worth a word.
    const bad = all.find((r) => r.status === "rejected");
    if (!good.length && bad) setError(bad.reason);
    setWorlds(good.filter((w) => !w.problem).sort((x, y) => (y.lastPlayed ?? 0) - (x.lastPlayed ?? 0)));
  };
  // The list of instances can still be on its way when this opens.
  createEffect(on(createMemo(() => (instancesLoaded() ? ids() : undefined)), (x) => x !== undefined && void load(x)));
  const nameOf = (id: string) => instances().find((i) => i.id === id)?.name ?? "";
  const shown = createMemo(() => (worlds() ?? []).filter((w) => `${cleanName(w.name)} ${nameOf(w.instance)}`.toLowerCase().includes(text().trim().toLowerCase())));
  return (
    <Show when={worlds()} fallback={<div class="col"><For each={[1, 2, 3]}>{() => <Skeleton h="60px" r="var(--p-radius-m)" />}</For></div>}>
      <Show when={worlds()!.length} fallback={error() ? <ErrorNote error={error()} retry={() => load(ids())} /> : <Empty icon="globe" title={t("hosting.noWorlds")}>{t("hosting.noWorldsBody")}</Empty>}>
        <div class="col">
          <p class="soft">{t("hosting.worldHint")}</p>
          <Show when={worlds()!.length > 6}>
            <SearchField value={text()} onInput={setText} placeholder={t("common.search")} />
          </Show>
          <div class="list hst-pick">
            <For each={shown().slice(0, 100)} fallback={<Empty icon="search" title={t("common.noResults")} />}>
              {(w) => (
                <button type="button" class="list-row" data-hover disabled={w.open} onClick={() => props.onPick(w)}>
                  <WorldIcon world={w} size={40} />
                  <span class="grow">
                    <b class="truncate">{cleanName(w.name)}</b>
                    <span class="muted truncate">{w.open ? t("hosting.worldOpen") : `${nameOf(w.instance)} · ${ago(w.lastPlayed)}`}</span>
                  </span>
                  <Icon name={w.open ? "lock" : "chevron-right"} />
                </button>
              )}
            </For>
          </div>
          <Show when={shown().length > 100}>
            <span class="hint">{t("hosting.moreWorlds", { n: num(shown().length - 100) })}</span>
          </Show>
        </div>
      </Show>
    </Show>
  );
}
