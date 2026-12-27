import { createEffect, createMemo, createSignal, For, on, onCleanup, Show } from "solid-js";
import { ApiError, assetUrl, call } from "../../api/client";
import type { Instance, KnownServer, ServerEntry, ServerPack, ServerStatus, TexturePolicy } from "../../api/types";
import { copyText } from "../../lib/files";
import { num, t } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { instanceById, instances } from "../../lib/state";
import { play } from "../../shell/actions";
import { openCreate } from "../../shell/create";
import { InstanceIcon } from "../../ui/art";
import { Button, Callout, Checkbox, confirm, Dialog, errorText, Icon, Select, Spinner, TextField, toast } from "../../ui/kit";
import { InstancePicker } from "../worlds/actions";
import { openDialog } from "../worlds/shared";
import { accepts, Latency, MotdView, pingError, publicAddress, ServerIcon, statusOf } from "./shared";

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** The entry of an instance for an address. Positions move, so it is looked up right before a change. */
async function entryIn(instance: string, address: string): Promise<ServerEntry | undefined> {
  return (await call("servers.list", { instance })).find((e) => !e.hidden && same(e.address, address));
}

// ---- join ------------------------------------------------------------------------------------

export interface JoinInfo {
  name: string;
  address: string;
  /** Instances that already have it, best first. */
  instances?: string[];
  versions?: string[];
  versionName?: string | null;
  recommended?: string | null;
  modded?: boolean | null;
  pack?: ServerPack | null;
}

export const chooseInstance = (s: JoinInfo) => openDialog((close) => <JoinDialog server={s} close={close} />);

function JoinDialog(props: { server: JoinInfo; close: () => void }) {
  const s = props.server;
  const text = () => s.versionName ?? statusOf(s.address)?.version;
  const fit = (i: Instance) => accepts(text(), s.versions, i.mcVersion);
  const rank = (i: Instance) => ({ yes: 0, maybe: 1, no: 2 })[fit(i)] * 10 + (s.instances?.includes(i.id) ? 0 : 1);
  const [to, setTo] = createSignal([...instances()].sort((a, b) => rank(a) - rank(b)).find((i) => fit(i) !== "no")?.id);
  const [save, setSave] = createSignal(true);
  const has = () => !!s.instances?.includes(to()!);
  const newest = () => s.recommended ?? s.versions?.find((v) => /^\d+(\.\d+)+$/.test(v)) ?? "";
  const go = async () => {
    const id = to()!;
    if (save() && !has() && !(await entryIn(id, s.address))) await call("servers.add", { instance: id, server: { name: s.name, address: s.address } });
    props.close();
    await play(id, { type: "server", address: s.address });
  };
  return (
    <Dialog
      open
      title={t("servers.joinTitle", { name: s.name })}
      onClose={props.close}
      footer={
        <>
          <Button
            icon="plus"
            onClick={() => {
              props.close();
              openCreate("new", { name: s.name.slice(0, 40), ...(newest() ? { version: newest() } : {}) });
            }}
          >
            {t("shell.newInstance")}
          </Button>
          <Button tone="primary" icon="play" disabled={!to()} onClick={go}>
            {t("servers.join")}
          </Button>
        </>
      }
    >
      <div class="col gap-l">
        <Show when={s.pack}>
          {(p) => (
            <Callout
              tone="accent"
              icon="package"
              title={t("servers.needsPack", { name: p().name ?? s.name })}
              actions={
                <Button size="s" tone="primary" onClick={() => (props.close(), navigate(`/project/${p().provider}/${encodeURIComponent(p().projectId)}`))}>
                  {t("servers.seePack")}
                </Button>
              }
            >
              {t("servers.needsPackHint")}
            </Callout>
          )}
        </Show>
        <Show when={s.modded && !s.pack}>
          <Callout tone="warn">{t("servers.moddedHint")}</Callout>
        </Show>
        <div class="col gap-s">
          <b>{t("servers.playWith")}</b>
          <InstancePicker
            value={to()}
            onChange={setTo}
            order={rank}
            note={(i) => (fit(i) === "yes" ? { text: t("servers.fits") } : fit(i) === "no" ? { text: t("servers.wrongVersion"), warn: true } : undefined)}
          />
          <Show when={text() || s.versions?.length}>
            <span class="hint">{t("servers.serverSays", { text: (s.versions?.length ? s.versions.slice(0, 6).join(", ") : text()!).replace(/§./g, "") })}</span>
          </Show>
        </div>
        <Show when={to() && !has()}>
          <div class="row" onClick={() => setSave(!save())}>
            <Checkbox checked={save()} onChange={setSave} label={t("servers.alsoSave")} />
            <span>{t("servers.alsoSave")}</span>
          </div>
        </Show>
      </div>
    </Dialog>
  );
}

// ---- add and edit ----------------------------------------------------------------------------

export const addServer = (o: { instance?: string; name?: string; address?: string } = {}) => openDialog((close) => <ServerDialog {...o} close={close} />);
export const editServer = (s: KnownServer, only?: string) => openDialog((close) => <ServerDialog edit={s} instance={only} close={close} />);

function ServerDialog(props: { edit?: KnownServer; instance?: string; name?: string; address?: string; close: () => void }) {
  const old = props.edit;
  const [name, setName] = createSignal(old?.name ?? props.name ?? "");
  const [address, setAddress] = createSignal(old?.address ?? props.address ?? "");
  const [packs, setPacks] = createSignal<TexturePolicy>("ask");
  const [touched, setTouched] = createSignal(false);
  const [into, setInto] = createSignal<string[]>(old ? (props.instance ? [props.instance] : old.instances) : props.instance ? [props.instance] : instances().slice(0, 1).map((i) => i.id));
  if (old) void entryIn(into()[0]!, old.address).then((e) => e && !touched() && setPacks(e.acceptTextures == null ? "ask" : e.acceptTextures ? "accept" : "refuse"));

  // Live preview, once typing pauses.
  const [status, setStatus] = createSignal<ServerStatus>();
  const [bad, setBad] = createSignal<unknown>();
  const [asking, setAsking] = createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let ticket = 0;
  createEffect(
    on(address, (a) => {
      clearTimeout(timer);
      const mine = ++ticket;
      setBad();
      if (!a.trim()) return void (setStatus(), setAsking(false));
      setAsking(true);
      timer = setTimeout(async () => {
        try {
          const s = await call("servers.ping", { address: a.trim() });
          if (mine === ticket) setStatus(s);
        } catch (e) {
          if (mine === ticket) (setStatus(), setBad(e));
        } finally {
          if (mine === ticket) setAsking(false);
        }
      }, 450);
    }),
  );
  onCleanup(() => (clearTimeout(timer), ticket++));

  const invalid = () => bad() instanceof ApiError && (bad() as ApiError).key === "error.servers.address";
  const save = async () => {
    const server = { name: name().trim() || publicAddress(address().trim()), address: address().trim(), acceptTextures: packs() };
    if (old) {
      for (const instance of into()) {
        const e = await entryIn(instance, old.address);
        if (e) await call("servers.update", { instance, index: e.index, expect: e.address, server });
      }
    } else {
      let added = 0;
      for (const instance of into()) {
        if (await entryIn(instance, server.address)) continue;
        await call("servers.add", { instance, server });
        added++;
      }
      if (!added) return void toast({ tone: "info", title: t("servers.alreadySaved") });
    }
    props.close();
    toast({ tone: "ok", title: old ? t("servers.saved") : t("servers.added", { name: server.name }) });
  };
  return (
    <Dialog
      open
      title={old ? t("servers.editTitle") : t("servers.addTitle")}
      onClose={props.close}
      footer={
        <>
          <Button onClick={props.close}>{t("common.cancel")}</Button>
          <Button tone="primary" disabled={!address().trim() || invalid() || !into().length} onClick={save}>
            {old ? t("common.save") : t("servers.add")}
          </Button>
        </>
      }
    >
      <div class="col gap-l">
        <div class="label">
          <span>{t("servers.address")}</span>
          <TextField value={address()} onInput={setAddress} placeholder="play.example.com" invalid={invalid()} aria-label={t("servers.address")} autofocus />
        </div>
        <div class="sv-preview" aria-live="polite">
          <Show
            when={status()?.online && status()}
            fallback={
              <div class="row muted">
                <Show when={asking()} fallback={<Icon name={address().trim() ? "wifi-off" : "radio"} />}>
                  <Spinner />
                </Show>
                <span>{asking() ? t("servers.asking") : bad() || status()?.error ? (bad() ? errorText(bad()) : pingError(status()!.error)).title : t("servers.previewHint")}</span>
              </div>
            }
          >
            {(s) => (
              <div class="row">
                <ServerIcon src={s().icon} size={52} />
                <div class="grow">
                  <MotdView motd={s().motd} />
                </div>
                <div class="sv-count">
                  <span class="num">{num(s().players?.online ?? 0)}</span>
                  <Latency ms={s().latencyMs} />
                </div>
              </div>
            )}
          </Show>
        </div>
        <div class="label">
          <span>{t("servers.name")}</span>
          <TextField value={name()} onInput={setName} placeholder={publicAddress(address()) || t("servers.namePlaceholder")} aria-label={t("servers.name")} />
        </div>
        <div class="label">
          <span>{t("servers.packs")}</span>
          <Select
            label={t("servers.packs")}
            value={packs()}
            onChange={(v) => (setTouched(true), setPacks(v))}
            options={[
              { value: "ask", label: t("servers.packs_ask") },
              { value: "accept", label: t("servers.packs_accept") },
              { value: "refuse", label: t("servers.packs_refuse") },
            ]}
          />
        </div>
        <Show when={!old && !props.instance && instances().length > 1}>
          <div class="label">
            <span>{t("servers.addTo")}</span>
            <InstanceChecks value={into()} onChange={setInto} />
          </div>
        </Show>
        <Show when={old && into().length > 1}>
          <span class="hint">{t("servers.editAll", { count: into().length })}</span>
        </Show>
      </div>
    </Dialog>
  );
}

function InstanceChecks(props: { value: string[]; onChange: (v: string[]) => void; exclude?: string[] }) {
  const list = createMemo(() => instances().filter((i) => !props.exclude?.includes(i.id)));
  const toggle = (id: string) => props.onChange(props.value.includes(id) ? props.value.filter((x) => x !== id) : [...props.value, id]);
  return (
    <div class="wl-picker">
      <For each={list()}>
        {(i) => (
          <div class="menu-item" onClick={() => toggle(i.id)}>
            <Checkbox checked={props.value.includes(i.id)} onChange={() => toggle(i.id)} label={i.name} />
            <InstanceIcon instance={i} size={26} />
            <span class="truncate grow">{i.name}</span>
            <span class="muted wl-small">{i.mcVersion}</span>
          </div>
        )}
      </For>
    </div>
  );
}

// ---- copy and remove -------------------------------------------------------------------------

export const copyServer = (s: KnownServer) => openDialog((close) => <CopyDialog server={s} close={close} />);

function CopyDialog(props: { server: KnownServer; close: () => void }) {
  const [to, setTo] = createSignal<string[]>([]);
  const run = async () => {
    const from = props.server.instances[0]!;
    const e = await entryIn(from, props.server.address);
    if (!e) throw new ApiError({ code: "not_found", message: t("servers.moved") });
    const { added } = await call("servers.copy", { instance: from, indexes: [e.index], to: to() });
    props.close();
    toast({ tone: "ok", title: t("servers.copied", { count: added }) });
  };
  return (
    <Dialog
      open
      title={t("servers.copyTitle", { name: props.server.name })}
      onClose={props.close}
      footer={
        <Button tone="primary" icon="copy" disabled={!to().length} onClick={run}>
          {t("common.copy")}
        </Button>
      }
    >
      <Show when={props.server.instances.length < instances().length} fallback={<p class="soft">{t("servers.everywhere")}</p>}>
        <InstanceChecks value={to()} onChange={setTo} exclude={props.server.instances} />
      </Show>
    </Dialog>
  );
}

async function iconData(url: string | null | undefined): Promise<string | undefined> {
  if (!url) return undefined;
  try {
    const blob = await (await fetch(assetUrl(url))).blob();
    return await new Promise((resolve, reject) => {
      const r = new FileReader();
      r.onload = () => resolve(r.result as string);
      r.onerror = reject;
      r.readAsDataURL(blob);
    });
  } catch {
    return undefined;
  }
}

/** Take a server off the list of one instance, or of all that have it. The toast puts it back. */
export async function removeServer(s: KnownServer, from: string[]) {
  if (from.length > 1) {
    const yes = await confirm({
      title: t("servers.removeTitle", { name: s.name }),
      body: t("servers.removeBody", { list: from.map((i) => instanceById(i)?.name ?? i).join(", ") }),
      confirm: t("common.remove"),
      tone: "danger",
      icon: "trash-2",
    });
    if (!yes) return;
  }
  const gone: { instance: string; entry: ServerEntry; icon?: string }[] = [];
  for (const instance of from) {
    const entry = await entryIn(instance, s.address);
    if (!entry) continue;
    const icon = await iconData(entry.icon);
    await call("servers.remove", { instance, index: entry.index, expect: entry.address });
    gone.push({ instance, entry, icon });
  }
  toast({
    tone: "ok",
    title: t("servers.removed", { name: s.name }),
    action: {
      label: t("common.undo"),
      run: async () => {
        for (const g of gone)
          await call("servers.add", {
            instance: g.instance,
            index: g.entry.index,
            server: { name: g.entry.name, address: g.entry.address, icon: g.icon, acceptTextures: g.entry.acceptTextures == null ? "ask" : g.entry.acceptTextures ? "accept" : "refuse" },
          });
      },
    },
  });
}

export async function copyAddress(address: string) {
  await copyText(publicAddress(address));
  toast({ tone: "ok", title: t("servers.addressCopied") });
}
