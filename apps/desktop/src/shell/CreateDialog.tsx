import { createEffect, createMemo, createSignal, For, Match, Show, Switch } from "solid-js";
import { callRaw } from "../api/client";
import type { Instance, LoaderKind, TaskInfo } from "../api/types";
import { t } from "../lib/i18n";
import { navigate } from "../lib/router";
import { waitTask } from "../lib/state";
import { Block, BLOCK_NAMES } from "../ui/art";
import { Button, Checkbox, Dialog, ErrorNote, Icon, Select, Skeleton, Tabs, TextField, toast, toastError } from "../ui/kit";
import { pickFile } from "../lib/files";
import type { CreateTab } from "./create";
import { LOADERS, loaderName } from "./loaders";
import "./create.css";

interface VersionInfo {
  id: string;
  kind: "release" | "snapshot" | "beta" | "alpha" | "april_fools";
  releasedAt: number;
}
interface LoaderInfo {
  kind: LoaderKind;
  versions: { version: string; stable: boolean }[];
  recommended?: string | null;
}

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
  await installPack({ path });
}

async function installPack(source: Record<string, unknown>) {
  try {
    const done = await waitTask((await callRaw("packs.install", source)) as TaskInfo);
    const i = done.result as Instance;
    toast({ tone: "ok", title: t("create.ready", { name: i.name }), action: { label: t("common.open"), run: () => navigate(`/instance/${i.id}`) } });
  } catch (e) {
    toastError(e);
  }
}

function FromCode(props: { onClose: () => void }) {
  const [code, setCode] = createSignal("");
  const go = async () => {
    const value = code().trim();
    props.onClose();
    await installPack(/^https?:/.test(value) ? { url: value } : { code: value });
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
          if (code().trim()) void go();
        }}
      >
        <TextField fieldClass="grow" icon="link" value={code()} onInput={setCode} placeholder="PUMICE-…  /  https://…" />
        <Button tone="primary" type="submit" disabled={!code().trim()}>
          {t("common.install")}
        </Button>
      </form>
    </div>
  );
}

function NewInstance(props: { seed?: Record<string, string>; onClose: () => void }) {
  const [name, setName] = createSignal(props.seed?.name ?? "");
  const [block, setBlock] = createSignal(BLOCK_NAMES[Math.floor(Math.random() * BLOCK_NAMES.length)]!);
  const [versions, setVersions] = createSignal<VersionInfo[]>();
  const [error, setError] = createSignal<unknown>();
  const [all, setAll] = createSignal(false);
  const [version, setVersion] = createSignal(props.seed?.version ?? "");
  const [loader, setLoader] = createSignal<LoaderKind | "vanilla">((props.seed?.loader as LoaderKind) ?? "vanilla");
  const [loaders, setLoaders] = createSignal<LoaderInfo[]>();
  const [loaderVersion, setLoaderVersion] = createSignal("");
  const [advanced, setAdvanced] = createSignal(false);

  const load = async () => {
    setError();
    try {
      const list = (await callRaw("versions.list", {})) as VersionInfo[];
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
    callRaw("versions.loaders", { mcVersion: v })
      .then((l) => {
        if (version() !== v) return;
        const list = l as LoaderInfo[];
        setLoaders(list);
        if (loader() !== "vanilla" && !list.find((x) => x.kind === loader())?.versions.length) setLoader("vanilla");
      })
      .catch(() => version() === v && setLoaders([]));
  });

  const shown = createMemo(() => (versions() ?? []).filter((v) => all() || v.kind === "release" || v.id === version()));
  const available = (k: LoaderKind) => (loaders()?.find((l) => l.kind === k)?.versions.length ?? 0) > 0;
  const current = () => loaders()?.find((l) => l.kind === loader());
  const placeholder = () => (loader() === "vanilla" ? `Minecraft ${version()}` : `${loaderName(loader())} ${version()}`);

  const create = async () => {
    const title = name().trim() || placeholder();
    props.onClose();
    const l = loader();
    try {
      const task = (await callRaw("game.create", {
        name: title,
        mcVersion: version(),
        ...(l === "vanilla" ? {} : { loader: { kind: l, ...(loaderVersion() ? { version: loaderVersion() } : {}) } }),
        look: { icon: `block:${block()}` },
        install: true,
      })) as TaskInfo;
      if (task.subject) navigate(`/instance/${encodeURIComponent(task.subject)}`);
      const done = await waitTask(task);
      const i = done.result as Instance;
      toast({ tone: "ok", title: t("create.ready", { name: i.name }) });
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

      <div class="row between">
        <span class="muted" style={{ "font-size": "var(--p-text-s)" }}>
          {t("create.javaNote")}
        </span>
        <Button tone="primary" size="l" icon="plus" type="submit" disabled={!version()}>
          {t("create.create")}
        </Button>
      </div>
    </form>
  );
}

