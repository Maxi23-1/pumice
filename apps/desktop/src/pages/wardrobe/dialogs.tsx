import { createMemo, createSignal, For, type JSX, Show } from "solid-js";
import { call } from "../../api/client";
import type { AccountInfo, CurrentSkin, GameLayers, WardrobeSkin } from "../../api/types";
import { pickFiles } from "../../lib/files";
import { sayError, t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { instanceById, instances } from "../../lib/state";
import { loaderName } from "../../shell/loaders";
import { InstanceIcon } from "../../ui/art";
import { Button, Callout, Checkbox, Dialog, errorText, Icon, Spinner, Switch, TextField, toast, toastError } from "../../ui/kit";
import { OUTER, run } from "./parts";

/** What `skins.apply` leaves behind. */
interface SkinChange {
  instances: { instance: string; ok: boolean; error?: { message: string } | null }[];
}

/** Add files one after the other and report once. */
export async function addFiles(paths: string[]): Promise<WardrobeSkin | undefined> {
  let last: WardrobeSkin | undefined;
  let failed: unknown;
  let ok = 0;
  for (const path of paths) {
    try {
      last = await call("skins.add", { path });
      ok++;
    } catch (e) {
      failed = e;
    }
  }
  if (failed) toastError(failed);
  if (ok) toast({ tone: "ok", title: ok > 1 ? t("wardrobe.addedMany", { count: ok }) : t("wardrobe.added", { name: last!.name }) });
  return last;
}

export function AddDialog(props: { onClose: () => void; onAdded: (s: WardrobeSkin) => void; onBlank: () => void }) {
  const [text, setText] = createSignal("");
  const [error, setError] = createSignal<unknown>();
  const [busy, setBusy] = createSignal(false);
  const done = (s: WardrobeSkin | undefined) => {
    if (!s) return;
    props.onAdded(s);
    props.onClose();
  };
  const files = async () => {
    const paths = await pickFiles({ title: t("wardrobe.chooseFile"), extensions: ["png"] });
    if (paths.length) done(await addFiles(paths));
  };
  const find = async () => {
    const v = text().trim();
    if (!v || busy()) return;
    setBusy(true);
    setError();
    try {
      const s = await call("skins.add", /[/:.]/.test(v) ? { url: v } : { player: v });
      toast({ tone: "ok", title: t("wardrobe.added", { name: s.name }) });
      done(s);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open width={500} title={t("wardrobe.add")} onClose={props.onClose}>
      <div class="col gap-l">
        <form
          class="label"
          onSubmit={(e) => {
            e.preventDefault();
            void find();
          }}
        >
          <span>{t("wardrobe.byName")}</span>
          <div class="row gap-s">
            <TextField
              fieldClass="grow"
              icon="user-round"
              value={text()}
              onInput={(v) => {
                setText(v);
                setError();
              }}
              placeholder={t("wardrobe.byNamePlaceholder")}
              invalid={!!error()}
              autofocus
            />
            <Button type="submit" tone="primary" disabled={!text().trim()} busy={busy()} onClick={() => void find()}>
              {t("common.add")}
            </Button>
          </div>
          <Show when={error()} fallback={<span class="hint">{t("wardrobe.byNameHint")}</span>}>
            {(e) => (
              <span class="hint" data-tone="danger" role="alert">
                {errorText(e()).title}. {errorText(e()).hint}
              </span>
            )}
          </Show>
        </form>
        <div class="wd-ways">
          <button type="button" class="dropzone" onClick={() => void files().catch(toastError)}>
            <Icon name="image-plus" size={26} />
            <b>{t("wardrobe.fromFile")}</b>
            <span class="hint">{t("wardrobe.fromFileHint")}</span>
          </button>
          <button type="button" class="dropzone" onClick={props.onBlank}>
            <Icon name="brush" size={26} />
            <b>{t("wardrobe.fromScratch")}</b>
            <span class="hint">{t("wardrobe.fromScratchHint")}</span>
          </button>
        </div>
      </div>
    </Dialog>
  );
}

/** A list of instances to tick. */
function InstancePicker(props: { chosen: string[]; onChange: (ids: string[]) => void; note?: (id: string) => JSX.Element }) {
  const all = () => props.chosen.length === instances().length;
  return (
    <div class="col gap-s">
      <button type="button" class="row gap-s wd-all" onClick={() => props.onChange(all() ? [] : instances().map((i) => i.id))}>
        <Checkbox checked={all() ? true : props.chosen.length ? "mixed" : false} onChange={() => props.onChange(all() ? [] : instances().map((i) => i.id))} label={t("wardrobe.allInstances")} />
        <span>{t("wardrobe.allInstances")}</span>
      </button>
      <div class="list wd-picker">
        <For each={instances()}>
          {(i) => {
            const on = () => props.chosen.includes(i.id);
            const flip = () => props.onChange(on() ? props.chosen.filter((x) => x !== i.id) : [...props.chosen, i.id]);
            return (
              <div class="list-row" data-hover="" onClick={flip}>
                <Checkbox checked={on()} onChange={flip} label={i.name} />
                <InstanceIcon instance={i} size={30} />
                <span class="grow truncate">{i.name}</span>
                <span class="muted">{props.note?.(i.id) ?? `${loaderName(i.loader?.kind)} ${i.mcVersion}`}</span>
              </div>
            );
          }}
        </For>
      </div>
    </div>
  );
}

/** Offline accounts wear a skin through a resource pack, so somebody has to say where. */
export function WearDialog(props: { skin: WardrobeSkin; account: AccountInfo; current?: CurrentSkin; onClose: () => void }) {
  const before = () => (props.current?.instances ?? []).filter((id) => instanceById(id));
  const [chosen, setChosen] = createSignal(before().length ? before() : instances().map((i) => i.id));
  const [failed, setFailed] = createSignal<Map<string, string>>();
  const wear = async () => {
    const removed = before().filter((id) => !chosen().includes(id));
    if (removed.length) await run("skins.reset", { account: props.account.id, instances: removed });
    if (chosen().length) {
      const r = (await run("skins.apply", { account: props.account.id, skin: props.skin.sha1, instances: chosen() })) as SkinChange;
      const bad = r.instances.filter((i) => !i.ok);
      if (bad.length) {
        // Stay open: the list is the best place to say which ones and why.
        setFailed(new Map(bad.map((i) => [i.instance, i.error ? sayError(i.error.message) : t("common.unknown")])));
        setChosen(r.instances.filter((i) => i.ok).map((i) => i.instance));
        return;
      }
      toast({ tone: "ok", title: t("wardrobe.wornIn", { name: props.skin.name, count: chosen().length }) });
    }
    props.onClose();
  };
  return (
    <Dialog
      open
      width={520}
      title={t("wardrobe.wearTitle", { name: props.skin.name })}
      onClose={props.onClose}
      footer={
        <Show
          when={!failed()}
          fallback={
            <Button tone="primary" onClick={props.onClose}>
              {t("common.done")}
            </Button>
          }
        >
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="shirt" disabled={!chosen().length && !before().length} onClick={wear}>
            {chosen().length ? t("wardrobe.wearIn", { count: chosen().length }) : t("wardrobe.takeOff")}
          </Button>
        </Show>
      }
    >
      <div class="col">
        <Show
          when={failed()}
          fallback={
            <>
              <Callout tone="info" title={t("wardrobe.offlineTitle", { name: props.account.name })}>
                {t("wardrobe.offlineBody")}
              </Callout>
              <InstancePicker chosen={chosen()} onChange={setChosen} />
            </>
          }
        >
          {(bad) => (
            <>
              <Callout tone="warn" title={t("wardrobe.wornPartly", { count: chosen().length })}>
                {t("wardrobe.wornPartlyBody")}
              </Callout>
              <div class="list wd-picker">
                <For each={[...bad()]}>
                  {([id, why]) => (
                    <div class="list-row">
                      <Show when={instanceById(id)}>{(i) => <InstanceIcon instance={i()} size={30} />}</Show>
                      <div class="grow">
                        <b class="truncate">{instanceById(id)?.name}</b>
                        <div class="muted">{why}</div>
                      </div>
                    </div>
                  )}
                </For>
              </div>
            </>
          )}
        </Show>
      </div>
    </Dialog>
  );
}

/** Which outer parts the game itself draws, a setting that lives in each instance. */
export function GameLayersDialog(props: { onClose: () => void }) {
  const [chosen, setChosen] = createSignal<string[]>(instances().map((i) => i.id));
  const [patch, setPatch] = createSignal<GameLayers>({});
  const now = useQuery("skins.gameLayers", () => ({ instances: instances().map((i) => i.id) }));
  const parts = [...OUTER.map((o) => o.id), "cape"] as (keyof GameLayers)[];
  /** On when every chosen instance shows it. */
  const shown = createMemo(() =>
    Object.fromEntries(parts.map((p) => [p, patch()[p] ?? (now() ?? []).filter((i) => i.supported && chosen().includes(i.instance)).every((i) => i.layers[p] !== false)])),
  );
  const hidden = (id: string) => {
    const l = now()?.find((i) => i.instance === id);
    if (!l) return undefined;
    if (!l.supported) return t("wardrobe.tooOld");
    const n = parts.filter((p) => l.layers[p] === false).length;
    return n ? t("wardrobe.hidesParts", { count: n }) : t("wardrobe.showsAll");
  };
  const save = async () => {
    await call("skins.setGameLayers", { instances: chosen(), layers: patch() });
    toast({ tone: "ok", title: t("wardrobe.gameLayersSaved", { count: chosen().length }) });
    props.onClose();
  };
  return (
    <Dialog
      open
      width={720}
      title={t("wardrobe.gameLayers")}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" disabled={!chosen().length || !Object.keys(patch()).length} onClick={save}>
            {t("wardrobe.applyTo", { count: chosen().length })}
          </Button>
        </>
      }
    >
      <p class="soft" style={{ "margin-bottom": "16px" }}>
        {t("wardrobe.gameLayersBody")}
      </p>
      <Show when={now()} fallback={<Spinner size={24} />}>
        <div class="wd-two">
          <div class="list">
            <For each={parts}>
              {(p) => (
                <label class="list-row wd-switch">
                  <span class="grow">{t(`wardrobe.part_${p}`)}</span>
                  <Switch label={t(`wardrobe.part_${p}`)} checked={!!shown()[p]} onChange={(v) => void setPatch({ ...patch(), [p]: v })} />
                </label>
              )}
            </For>
          </div>
          <InstancePicker chosen={chosen()} onChange={setChosen} note={hidden} />
        </div>
      </Show>
    </Dialog>
  );
}

export const reasonOf = (a: AccountInfo) => tx(a.reason);
