import { createEffect, createMemo, createSignal, For, Match, onMount, Show, Switch } from "solid-js";
import { callRaw } from "../../api/client";
import type { TaskInfo } from "../../api/types";
import { availableLanguages, bytes, chooseLanguage, language, percent, t, tx } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { appSettings, instances, loadThemes, setSettings, setUi, themes, ui } from "../../lib/state";
import { AccountsPanel } from "../../shell/AccountsPanel";
import { openCreate } from "../../shell/create";
import { TitleBar } from "../../shell/TitleBar";
import { ACCENTS, DEFAULT_SEED } from "../../theme/palette";
import { Logo, Wordmark } from "../../ui/art";
import { Badge, Button, Callout, Checkbox, Empty, Icon, type IconName, Progress, Segmented, Select, Skeleton, toastError } from "../../ui/kit";
import { GalleryButton } from "../settings/gallery";
import * as bring from "./bring";
import { MiniApp } from "./MiniApp";
import { saveShare, Share } from "./Share";
import "./onboarding.css";

const STEPS = ["hello", "style", "color", "account", "import", "share", "tune", "done"] as const;

export default function Onboarding() {
  const [at, setAt] = createSignal(0);
  const step = () => STEPS[at()]!;
  const go = (d: number) => setAt(Math.max(0, Math.min(STEPS.length - 1, at() + d)));
  const finish = async (path = "/") => {
    navigate(path, { replace: true });
    await setSettings({ onboarded: true });
  };
  const next = () => {
    // Going on means "yes" to what is on screen. The copies go on in the background.
    if (step() === "import" && bring.picked().length) void bring.bring();
    if (step() === "share") void saveShare().catch(toastError);
    go(1);
  };
  void loadThemes();
  const split = () => ["hello", "style", "color"].includes(step());
  return (
    <div class="onb-frame" data-part="onboarding">
      <TitleBar />
      <main class="onb" data-split={split() ? "" : undefined}>
        <section class="onb-main">
          <ol class="onb-dots" aria-label={t("onboarding.progress", { n: at() + 1, total: STEPS.length })}>
            <For each={STEPS}>{(_, i) => <li data-state={i() < at() ? "past" : i() === at() ? "now" : "next"} />}</For>
          </ol>
          <div class="onb-body">
            <Switch>
              <Match when={step() === "hello"}>
                <Hello />
              </Match>
              <Match when={step() === "style"}>
                <Style />
              </Match>
              <Match when={step() === "color"}>
                <Color />
              </Match>
              <Match when={step() === "account"}>
                <Heading title={t("onboarding.accountTitle")} body={t("onboarding.accountBody")} />
                <AccountsPanel compact />
              </Match>
              <Match when={step() === "import"}>
                <Import />
              </Match>
              <Match when={step() === "share"}>
                <Heading title={t("onboarding.shareTitle")} body={t("onboarding.shareBody")} />
                <Share />
                <Callout icon="undo-2">{t("onboarding.shareSafe")}</Callout>
              </Match>
              <Match when={step() === "tune"}>
                <Tune />
              </Match>
              <Match when={step() === "done"}>
                <Done finish={finish} />
              </Match>
            </Switch>
          </div>
          <Show when={bring.now()}>{(n) => <Bringing name={n().name} task={n().task} />}</Show>
          <footer class="onb-foot">
            <Show when={at() > 0} fallback={<span />}>
              <Button tone="ghost" icon="arrow-left" onClick={() => go(-1)}>
                {t("common.back")}
              </Button>
            </Show>
            <Show when={step() !== "done"}>
              <div class="row gap-s">
                <Show when={step() === "account" || step() === "share" || (step() === "import" && bring.picked().length)}>
                  <Button tone="ghost" onClick={() => go(1)}>
                    {t("common.skip")}
                  </Button>
                </Show>
                <Button tone="primary" size="l" iconEnd="arrow-right" onClick={next}>
                  {at() === 0 ? t("onboarding.start") : step() === "import" && bring.picked().length ? t("onboarding.importNext") : t("common.next")}
                </Button>
              </div>
            </Show>
          </footer>
        </section>
        <Show when={split()}>
          <aside class="onb-side" aria-hidden="true">
            <MiniApp />
          </aside>
        </Show>
      </main>
    </div>
  );
}

const Heading = (props: { title: string; body?: string }) => (
  <header class="onb-head">
    <h1>{props.title}</h1>
    <Show when={props.body}>
      <p>{props.body}</p>
    </Show>
  </header>
);

function Hello() {
  return (
    <>
      <div class="onb-logo">
        <Wordmark height={76} />
      </div>
      <Heading title={t("onboarding.helloTitle")} body={t("onboarding.helloBody")} />
      <ul class="onb-points">
        <For each={["fast", "all", "safe"] as const}>
          {(k) => (
            <li>
              <Icon name={({ fast: "zap", all: "boxes", safe: "undo-2" } as const)[k]} />
              <div>
                <b>{t(`onboarding.${k}`)}</b>
                <span>{t(`onboarding.${k}Body`)}</span>
              </div>
            </li>
          )}
        </For>
      </ul>
      <div class="row">
        <Icon name="languages" class="muted" />
        <Select
          label={t("onboarding.language")}
          value={language()}
          onChange={(v) => void chooseLanguage(v)}
          options={availableLanguages().map((l) => ({ value: l.id, label: l.name }))}
          style={{ width: "230px" }}
        />
      </div>
    </>
  );
}

function Style() {
  const community = () => themes().filter((x) => !["pumice", "blocks"].includes(x.id));
  const pick = (id: string) => void setUi({ theme: id });
  return (
    <>
      <Heading title={t("onboarding.styleTitle")} body={t("onboarding.styleBody")} />
      <div class="onb-styles" role="radiogroup" aria-label={t("onboarding.styleTitle")}>
        <For each={["pumice", "blocks"] as const}>
          {(id) => (
            <button type="button" role="radio" aria-checked={ui().theme === id} class="onb-style" data-look={id} onClick={() => pick(id)}>
              <span class="onb-swatch" data-look={id}>
                <i />
                <i />
                <i />
              </span>
              <b>{t(`onboarding.style_${id}`)}</b>
              <span class="muted">{t(`onboarding.style_${id}Body`)}</span>
            </button>
          )}
        </For>
      </div>
      <div class="label">
        <span>{t("onboarding.moreThemes")}</span>
        <div class="row wrap gap-s">
          <For each={community()}>
            {(x) => (
              <button type="button" class="chip" aria-pressed={ui().theme === x.id} onClick={() => pick(x.id)}>
                <span class="dot" style={{ background: x.seed.black ? "#000" : x.seed.hue === undefined ? "#8d8d8d" : `oklch(0.6 0.14 ${x.seed.hue})`, "box-shadow": "0 0 0 1px var(--p-line-strong)" }} />
                {x.name}
              </button>
            )}
          </For>
          <GalleryButton tone="ghost" />
        </div>
      </div>
      <div class="label">
        <span>{t("onboarding.mode")}</span>
        <Segmented
          label={t("onboarding.mode")}
          value={ui().mode}
          onChange={(mode) => void setUi({ mode })}
          options={[
            { value: "auto", label: t("onboarding.modeAuto"), icon: "monitor" },
            { value: "dark", label: t("onboarding.modeDark"), icon: "moon" },
            { value: "light", label: t("onboarding.modeLight"), icon: "sun" },
          ]}
        />
      </div>
    </>
  );
}

function Color() {
  const current = () => ui().accent ?? DEFAULT_SEED.accent;
  const custom = () => !ACCENTS.some((a) => a.hex === current());
  return (
    <>
      <Heading title={t("onboarding.colorTitle")} body={t("onboarding.colorBody")} />
      <div class="onb-colors" role="radiogroup" aria-label={t("onboarding.colorTitle")}>
        <For each={ACCENTS}>
          {(a) => (
            <button type="button" role="radio" aria-checked={current() === a.hex} onClick={() => void setUi({ accent: a.hex })}>
              <i style={{ background: a.hex }}>
                <Show when={current() === a.hex}>
                  <Icon name="check" />
                </Show>
              </i>
              <span>{t(`onboarding.color_${a.id}`)}</span>
            </button>
          )}
        </For>
        <label class="onb-custom" data-on={custom() ? "" : undefined}>
          <i style={{ background: custom() ? current() : undefined }}>
            <Icon name="pipette" />
          </i>
          <span>{t("onboarding.colorCustom")}</span>
          <input type="color" value={current()} onInput={(e) => void setUi({ accent: e.currentTarget.value })} />
        </label>
      </div>
      <div class="label">
        <span>{t("onboarding.dock")}</span>
        <Segmented
          label={t("onboarding.dock")}
          value={ui().dock.side}
          onChange={(side) => void setUi({ dock: { side } })}
          options={(["left", "bottom", "top", "right"] as const).map((v) => ({ value: v, label: t(`shell.dock_${v}`), icon: `panel-${v}` as IconName }))}
        />
      </div>
    </>
  );
}

const Bringing = (props: { name: string; task?: TaskInfo }) => (
  <div class="onb-bring" role="status">
    <div class="row between gap-s">
      <b class="truncate">{t("onboarding.importing", { name: props.name })}</b>
      <span class="muted num">{props.task?.progress != null ? percent(props.task.progress) : ""}</span>
    </div>
    <Progress value={props.task?.progress} />
    <span class="muted truncate">{tx(props.task?.stage) || t("onboarding.importingHint")}</span>
  </div>
);

function Import() {
  onMount(() => void bring.look());
  return (
    <>
      <Heading title={t("onboarding.importTitle")} body={t("onboarding.importBody")} />
      <Show when={bring.found()} fallback={<For each={[1, 2, 3]}>{() => <Skeleton h="64px" r="14px" />}</For>}>
        <Show when={bring.found()!.length} fallback={<Empty icon="scan-search" title={t("onboarding.importNone")}>{t("onboarding.importNoneBody")}</Empty>}>
          <div class="list">
            <For each={bring.found()}>
              {(d) => (
                <button type="button" class="list-row" data-hover style={{ width: "100%" }} onClick={() => bring.toggle(d.path)}>
                  <Switch>
                    <Match when={bring.stateOf(d.path) === "done"}>
                      <Icon name="circle-check" style={{ color: "var(--p-ok)" }} />
                    </Match>
                    <Match when={["waiting", "running"].includes(bring.stateOf(d.path) ?? "")}>
                      <Icon name="loader-circle" spin />
                    </Match>
                    <Match when>
                      <Checkbox checked={bring.picked().includes(d.path)} onChange={() => bring.toggle(d.path)} label={d.name} />
                    </Match>
                  </Switch>
                  <span class="grow">
                    <b>{d.name}</b>
                    <span class="muted truncate" style={{ display: "block", "font-size": "var(--p-text-s)" }}>
                      {d.path}
                    </span>
                  </span>
                  <Badge>{t("onboarding.instances", { count: d.instances })}</Badge>
                </button>
              )}
            </For>
          </div>
          <Show when={bring.brought()}>
            <Callout tone="ok" title={t("onboarding.imported", { count: bring.brought() })}>
              {t("onboarding.importUndo")}
            </Callout>
          </Show>
        </Show>
      </Show>
      <Callout icon="shield-check">{t("onboarding.importSafe")}</Callout>
    </>
  );
}

function Tune() {
  const [hw, setHw] = createSignal<{ totalRamMb: number; cpu: string; cpuThreads: number }>();
  void callRaw("app.info").then((i) => setHw(i as never));
  const onLaunch = createMemo(() => appSettings()?.onLaunch ?? "hibernate");
  return (
    <>
      <Heading title={t("onboarding.tuneTitle")} body={t("onboarding.tuneBody")} />
      <div class="onb-hw">
        <div class="card" data-pad>
          <Icon name="cpu" size={22} />
          <b class="clamp-2">{hw()?.cpu || t("common.unknown")}</b>
          <span class="muted">{t("onboarding.threads", { count: hw()?.cpuThreads ?? 0 })}</span>
        </div>
        <div class="card" data-pad>
          <Icon name="memory-stick" size={22} />
          <b>{hw() ? bytes(hw()!.totalRamMb * 1024 * 1024) : "…"}</b>
          <span class="muted">{t("onboarding.ram")}</span>
        </div>
      </div>
      <div class="label">
        <span>{t("onboarding.whenPlaying")}</span>
        <div class="col gap-s" role="radiogroup">
          <For each={["hibernate", "minimize", "keep"] as const}>
            {(v) => (
              <button type="button" role="radio" class="onb-choice" aria-checked={onLaunch() === v} onClick={() => void setSettings({ onLaunch: v })}>
                <Icon name={({ hibernate: "leaf", minimize: "minimize", keep: "monitor" } as const)[v] as IconName} />
                <span class="grow">
                  <b>{t(`onboarding.${v}`)}</b>
                  <span class="muted">{t(`onboarding.${v}Body`)}</span>
                </span>
                <Show when={v === "hibernate"}>
                  <Badge tone="accent">{t("onboarding.recommended")}</Badge>
                </Show>
              </button>
            )}
          </For>
        </div>
      </div>
    </>
  );
}

function Done(props: { finish: (path?: string) => Promise<void> }) {
  createEffect(() => void instances());
  return (
    <>
      <div class="onb-logo">
        <Logo size={96} />
      </div>
      <Heading title={t("onboarding.doneTitle")} body={instances().length ? t("onboarding.doneHave", { count: instances().length }) : t("onboarding.doneBody")} />
      <div class="onb-next">
        <button type="button" class="card" data-pad data-hover onClick={() => void props.finish().then(() => openCreate())}>
          <Icon name="box" size={26} />
          <b>{t("onboarding.nextNew")}</b>
          <span class="muted">{t("onboarding.nextNewBody")}</span>
        </button>
        <button type="button" class="card" data-pad data-hover onClick={() => void props.finish("/discover?kind=modpack")}>
          <Icon name="package-search" size={26} />
          <b>{t("onboarding.nextPack")}</b>
          <span class="muted">{t("onboarding.nextPackBody")}</span>
        </button>
      </div>
      <Button tone="primary" size="l" icon="house" onClick={() => props.finish()}>
        {t("onboarding.finish")}
      </Button>
      <span class="muted">{t("onboarding.palette")}</span>
    </>
  );
}

