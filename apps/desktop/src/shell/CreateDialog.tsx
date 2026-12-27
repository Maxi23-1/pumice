import { useQuery } from "../lib/query";
import { createEffect, createMemo, createSignal, For, Match, Show, Switch } from "solid-js";
import { call } from "../api/client";
import type { GameVersion, LoaderKind, LoaderList } from "../api/types";
import { t, tx } from "../lib/i18n";
import { navigate } from "../lib/router";
import { waitTask } from "../lib/state";
import { Block, BLOCK_NAMES } from "../ui/art";
import { Button, Checkbox, Dialog, ErrorNote, Icon, Select, Skeleton, Tabs, TextField, toast, toastError } from "../ui/kit";
import { pickFile } from "../lib/files";
import type { CreateTab } from "./create";
import { LOADERS, loaderName } from "./loaders";
import "./create.css";

export default function CreateDialog(props: { tab: CreateTab; seed?: Record<string, string>; onClose: () => void }) {
  const [tab, setTab] = createSignal<CreateTab>(props.tab);
  return (
    <Dialog open title={t("create.title")} width={680} onClose={props.onClose}>
      <Tabs
        value={tab()}
        onChange={setTab}
        tabs={[
          { value: "new", label: t("create.tabNew"), icon: "box" },
          { value: "modpack", label: t("create.tabModpack"), icon: "package" },
          { value: "import", label: t("create.tabImport"), icon: "folder-input" },
        ]}
      />
      <div style={{ "padding-top": "20px" }}>
        <Switch>
          <Match when={tab() === "new"}>
            <NewInstance seed={props.seed} onClose={props.onClose} />
          </Match>
          <Match when={tab() === "modpack"}>
            <div class="create-choices">
              <button type="button" class="card" data-pad data-hover onClick={() => (props.onClose(), navigate("/discover?kind=modpack"))}>
                <Icon name="compass" size={26} />
                <b>{t("create.browsePacks")}</b>
                <span class="muted">{t("create.browsePacksHint")}</span>
              </button>
              <button type="button" class="card" data-pad data-hover onClick={() => void importFile(props.onClose)}>
                <Icon name="file-archive" size={26} />
                <b>{t("create.fromFile")}</b>
                <span class="muted">{t("create.fromFileHint")}</span>
              </button>
              <FromCode onClose={props.onClose} />
            </div>
          </Match>
          <Match when={tab() === "import"}>
            <div class="create-choices">
              <button type="button" class="card" data-pad data-hover onClick={() => (props.onClose(), navigate("/tools/import"))}>
                <Icon name="folder-input" size={26} />
                <b>{t("create.otherLaunchers")}</b>
                <span class="muted">{t("create.otherLaunchersHint")}</span>
              </button>
              <button type="button" class="card" data-pad data-hover onClick={() => void importFile(props.onClose)}>
                <Icon name="file-archive" size={26} />
                <b>{t("create.fromFile")}</b>
                <span class="muted">{t("create.fromFileHint")}</span>
              </button>
              <FromCode onClose={props.onClose} />
            </div>
          </Match>
        </Switch>
      </div>
    </Dialog>
  );
}

async function importFile(close: () => void) {
  const path = await pickFile({ title: t("create.fromFile"), extensions: ["mrpack", "zip", "pumice"] });
  if (!path) return;
  close();
  navigate(`/tools/import?path=${encodeURIComponent(path)}`);
}

function FromCode(props: { onClose: () => void }) {
  const [code, setCode] = createSignal("");
  const go = () => {
    const value = code().trim();
    props.onClose();
    navigate(`/tools/import?${/^https?:/.test(value) ? "url" : "code"}=${encodeURIComponent(value)}`);
  };
  return (
    <div class="card wide" data-pad>
      <b>{t("create.fromCode")}</b>
      <span class="muted">{t("create.fromCodeHint")}</span>
      <form
        class="row"
        style={{ "margin-top": "10px" }}
        onSubmit={(e) => {
          e.preventDefault();
          if (code().trim()) go();
        }}
      >
        <TextField fieldClass="grow" icon="link" value={code()} onInput={setCode} placeholder="PUMICE-…  /  https://…" />
        <Button tone="primary" type="submit" disabled={!code().trim()}>
          {t("common.next")}
        </Button>
      </form>
    </div>
  );
}

function NewInstance(props: { seed?: Record<string, string>; onClose: () => void }) {
  const [name, setName] = createSignal(props.seed?.name ?? "");
  const [block, setBlock] = createSignal(BLOCK_NAMES[Math.floor(Math.random() * BLOCK_NAMES.length)]!);
  const [versions, setVersions] = createSignal<GameVersion[]>();
  const [error, setError] = createSignal<unknown>();
  const [all, setAll] = createSignal(false);
  const [version, setVersion] = createSignal(props.seed?.version ?? "");
  const [loader, setLoader] = createSignal<LoaderKind | "vanilla">((props.seed?.loader as LoaderKind) ?? "vanilla");
  const [loaders, setLoaders] = createSignal<LoaderList[]>();
  const [loaderVersion, setLoaderVersion] = createSignal("");
  const [advanced, setAdvanced] = createSignal(false);
  // A different program that plays the same worlds, so it is offered quietly and explained.
  const [horizon, setHorizon] = createSignal(false);
  const engine = useQuery("horizon.status", () => (horizon() ? {} : undefined));

  const load = async () => {
    setError();
    try {
      const list = await call("versions.list", {});
      setVersions(list);
      if (!version()) setVersion(list.find((v) => v.kind === "release")?.id ?? list[0]!.id);
    } catch (e) {
      setError(e);
    }
  };
  void load();

  createEffect(() => {
    const v = version();
    if (!v) return;
    setLoaders();
    call("versions.loaders", { mcVersion: v })
      .then((list) => {
        if (version() !== v) return;
        setLoaders(list);
        if (loader() !== "vanilla" && !list.find((x) => x.kind === loader())?.versions.length) setLoader("vanilla");
      })
      .catch(() => version() === v && setLoaders([]));
  });

  const shown = createMemo(() => (versions() ?? []).filter((v) => all() || v.kind === "release" || v.id === version()));
  const available = (k: LoaderKind) => (loaders()?.find((l) => l.kind === k)?.versions.length ?? 0) > 0;
  const current = () => loaders()?.find((l) => l.kind === loader());
  const placeholder = () => (horizon() ? "Horizon" : loader() === "vanilla" ? `Minecraft ${version()}` : `${loaderName(loader())} ${version()}`);

  const create = async () => {
    const title = name().trim() || placeholder();
    props.onClose();
    const l = loader();
    try {
      const task = await call("game.create", {
        name: title,
        mcVersion: version(),
        ...(horizon() ? { game: "horizon" as const } : l === "vanilla" ? {} : { loader: { kind: l, ...(loaderVersion() ? { version: loaderVersion() } : {}) } }),
        look: { icon: `block:${block()}` },
        install: true,
      });
      if (task.subject) navigate(`/instance/${encodeURIComponent(task.subject)}`);
      await waitTask(task);
      toast({ tone: "ok", title: t("create.ready", { name: title }) });
    } catch (e) {
      toastError(e);
    }
  };

  return (
    <form
      class="col gap-l"
      onSubmit={(e) => {
        e.preventDefault();
        void create();
      }}
    >
      <Show when={error()}>
        <ErrorNote error={error()} retry={load} />
      </Show>
      <div class="row" style={{ gap: "18px", "align-items": "flex-start" }}>
        <div class="create-art">
          <Block name={block()} seed={name() || block()} size={96} />
        </div>
        <div class="grow col">
          <label class="label">
            <span>{t("create.name")}</span>
            <TextField value={name()} onInput={setName} placeholder={placeholder()} maxLength={64} autofocus />
          </label>
          <div class="create-blocks" role="radiogroup" aria-label={t("create.icon")}>
            <For each={BLOCK_NAMES}>
              {(b) => (
                <button type="button" role="radio" aria-checked={b === block()} aria-label={b} onClick={() => setBlock(b)}>
                  <Block name={b} size={28} />
                </button>
              )}
            </For>
          </div>
        </div>
      </div>

      <Show when={horizon()}>
        <div class="card row" data-pad style={{ gap: "14px", "align-items": "flex-start" }}>
          <Icon name="flask-conical" size={24} />
          <div class="grow">
            <b>{t("create.horizonTitle")}</b>
            <p class="hint">{engine() ? (engine()!.supported ? tx(engine()!.notice) : engine()!.reason ? tx(engine()!.reason!) : t("create.horizonNo")) : t("create.horizonHint")}</p>
            <Button size="s" icon="arrow-left" onClick={() => void setHorizon(false)}>
              {t("create.horizonBack")}
            </Button>
          </div>
        </div>
      </Show>
      <Show when={!horizon()}>
      <div class="label">
        <span>{t("create.version")}</span>
        <Show when={versions()} fallback={<Skeleton h="38px" r="12px" />}>
          <div class="row">
            <Select
              style={{ flex: 1 }}
              searchable
              value={version()}
              onChange={setVersion}
              label={t("create.version")}
              options={shown().map((v) => ({ value: v.id, label: v.id, hint: v.kind === "release" ? "" : t(`create.kind_${v.kind}`) }))}
            />
            <button type="button" class="row gap-s" onClick={() => setAll(!all())}>
              <Checkbox checked={all()} onChange={setAll} label={t("create.showAll")} />
              <span>{t("create.showAll")}</span>
            </button>
          </div>
        </Show>
      </div>

      <div class="label">
        <span>{t("create.loader")}</span>
        <div class="create-loaders" role="radiogroup" aria-label={t("create.loader")}>
          <button type="button" role="radio" aria-checked={loader() === "vanilla"} onClick={() => setLoader("vanilla")}>
            <b>{t("shell.vanilla")}</b>
            <span class="muted">{t("create.vanillaHint")}</span>
          </button>
          <For each={LOADERS}>
            {(l) => (
              <button type="button" role="radio" aria-checked={loader() === l.id} disabled={!!loaders() && !available(l.id)} onClick={() => (setLoader(l.id), setLoaderVersion(""))}>
                <b>{l.name}</b>
                <span class="muted">{loaders() && !available(l.id) ? t("create.notAvailable") : t(`create.${l.id}Hint`)}</span>
              </button>
            )}
          </For>
        </div>
      </div>

      <Show when={loader() !== "vanilla" && current()?.versions.length}>
        <Show
          when={advanced()}
          fallback={
            <Button tone="ghost" size="s" icon="settings-2" style={{ "align-self": "flex-start" }} onClick={() => void setAdvanced(true)}>
              {t("create.chooseLoaderVersion")}
            </Button>
          }
        >
          <div class="label">
            <span>{t("create.loaderVersion")}</span>
            <Select
              value={loaderVersion() || (current()!.recommended ?? current()!.versions[0]!.version)}
              onChange={setLoaderVersion}
              options={current()!.versions.slice(0, 200).map((v) => ({ value: v.version, label: v.version, hint: v.stable ? "" : "beta" }))}
            />
          </div>
        </Show>
      </Show>

      </Show>
      <div class="row between">
        <Show
          when={horizon()}
          fallback={
            <Button tone="ghost" size="s" icon="flask-conical" onClick={() => void setHorizon(true)}>
              {t("create.horizonTry")}
            </Button>
          }
        >
          <span />
        </Show>
        <Button tone="primary" size="l" icon="plus" type="submit" disabled={horizon() ? !engine()?.supported : !version()}>
          {t("create.create")}
        </Button>
      </div>
    </form>
  );
}

