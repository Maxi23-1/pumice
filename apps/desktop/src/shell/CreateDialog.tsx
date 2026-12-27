import { useQuery } from "../lib/query";
import { createEffect, createMemo, createSignal, For, Match, onCleanup, Show, Switch } from "solid-js";
import { call } from "../api/client";
import type { GameVersion, LoaderKind, LoaderList } from "../api/types";
import { t, tx } from "../lib/i18n";
import { navigate } from "../lib/router";
import { waitTask } from "../lib/state";
import type { OwnImage } from "../lib/image";
import { Block, randomBlock } from "../ui/art";
import { IconPicker } from "../ui/icon-picker";
import { LoaderIcon } from "../ui/loader-icon";
import { Button, Checkbox, Dialog, ErrorNote, Icon, Select, Skeleton, Tabs, TextField, toast, toastError } from "../ui/kit";
import { pickFile } from "../lib/files";
import type { CreateTab } from "./create";
import { LOADERS, loaderName } from "./loaders";
import { setImage } from "./looks";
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
  const [block, setBlock] = createSignal(randomBlock());
  const [photo, setPhoto] = createSignal<OwnImage>();
  onCleanup(() => photo() && URL.revokeObjectURL(photo()!.preview));
  const [versions, setVersions] = createSignal<GameVersion[]>();
  const [error, setError] = createSignal<unknown>();
  const [all, setAll] = createSignal(false);
  const [version, setVersion] = createSignal(props.seed?.version ?? "");
  const [loader, setLoader] = createSignal<LoaderKind | "vanilla">((props.seed?.loader as LoaderKind) ?? "vanilla");
  const [loaders, setLoaders] = createSignal<LoaderList[]>();
  const [loaderVersion, setLoaderVersion] = createSignal("");
  const [advanced, setAdvanced] = createSignal(false);
  // Not a loader but another program for the same worlds. To the person choosing it is one more kind of game.
  const [horizon, setHorizon] = createSignal(props.seed?.game === "horizon");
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
  const placeholder = () => (horizon() ? t("create.rust") : loader() === "vanilla" ? `Minecraft ${version()}` : `${loaderName(loader())} ${version()}`);

  const create = async () => {
    const title = name().trim() || placeholder();
    const picture = photo();
    setPhoto();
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
      if (task.subject && picture) void setImage(task.subject, "icon", picture).catch(toastError);
      if (task.subject) navigate(`/instance/${encodeURIComponent(task.subject)}`);
      await waitTask(task);
      toast({ tone: "ok", title: t("create.ready", { name: title }) });
    } catch (e) {
      toastError(e);
    }
  };

  return (
    <form
      class="col gap-l create-form"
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
          <Show when={photo()} fallback={<Block name={block()} size={104} />}>
            {(p) => <img class="tile-icon" src={p().preview} alt="" width={104} height={104} />}
          </Show>
        </div>
        <div class="grow col">
          <label class="label">
            <span>{t("create.name")}</span>
            <TextField value={name()} onInput={setName} placeholder={placeholder()} maxLength={64} autofocus />
          </label>
          <IconPicker value={photo() ? undefined : block()} image={photo()?.preview} onPick={(b) => (setPhoto(), setBlock(b))} onImage={(x) => void setPhoto(x)} />
        </div>
      </div>

      <div class="label">
        <span>{t("create.loader")}</span>
        <div class="create-loaders" role="radiogroup" aria-label={t("create.loader")}>
          <Kind id="vanilla" name={t("shell.vanilla")} hint={t("create.vanillaHint")} on={!horizon() && loader() === "vanilla"} pick={() => (setHorizon(false), setLoader("vanilla"))} />
          <For each={LOADERS}>
            {(l) => (
              <Kind
                id={l.id}
                name={l.name}
                hint={loaders() && !available(l.id) ? t("create.notAvailable") : t(`create.${l.id}Hint`)}
                on={!horizon() && loader() === l.id}
                off={!horizon() && !!loaders() && !available(l.id)}
                pick={() => (setHorizon(false), setLoader(l.id), setLoaderVersion(""))}
              />
            )}
          </For>
          <Kind id="horizon" name={t("create.rust")} hint={t("create.rustHint")} on={horizon()} pick={() => void setHorizon(true)} />
        </div>
      </div>
      <Show when={horizon() && engine() && !engine()!.supported}>
        <p class="hint">{engine()!.reason ? tx(engine()!.reason!) : t("create.horizonNo")}</p>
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
      <div class="row create-end">
        <Button tone="primary" size="l" icon="plus" type="submit" disabled={horizon() ? !engine()?.supported : !version()}>
          {t("create.create")}
        </Button>
      </div>
    </form>
  );
}

const Kind = (p: { id: string; name: string; hint: string; on: boolean; off?: boolean; pick: () => void }) => (
  <button type="button" role="radio" aria-checked={p.on} disabled={p.off} onClick={p.pick}>
    <LoaderIcon name={p.id} size={26} />
    <span class="grow">
      <b>{p.name}</b>
      <span class="muted">{p.hint}</span>
    </span>
  </button>
);
