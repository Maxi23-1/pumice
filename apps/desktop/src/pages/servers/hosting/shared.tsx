// What every part of "Your servers" needs: names, states, actions and small pieces.
import { createEffect, createMemo, createSignal, type JSX, on, onCleanup, Show } from "solid-js";
import { ApiError, assetUrl, call, callRaw, type Method, onEvent, type Params, type Yields } from "../../../api/client";
import type { HostStatus, Instance, ServerPhase, ServerView, Software, TaskInfo, TunnelStatus, TunnelTarget } from "../../../api/types";
import { copyText } from "../../../lib/files";
import { date, language, t } from "../../../lib/i18n";
import { navigate, pathname } from "../../../lib/router";
import { taskFor, waitTask } from "../../../lib/state";
import { toTrash } from "../../../lib/trash";
import { Block, defaultBlock } from "../../../ui/art";
import { Button, Checkbox, confirm, type IconName, type MenuEntry, prompt, type Status, toast, toastError } from "../../../ui/kit";
import { chooseInstance } from "../dialogs";

export const HOME = "/servers/hosting";
export const TABS = ["console", "players", "settings", "content", "backups", "friends"] as const;
export type Tab = (typeof TABS)[number];
export const serverPath = (id: string, tab?: Tab) => `${HOME}/${encodeURIComponent(id)}${tab && tab !== "console" ? `/${tab}` : ""}`;

// ---- names and states ------------------------------------------------------------------------

/** Names of products, the same in every language. */
const SOFTWARE: Record<Software, string> = {
  paper: "Paper",
  purpur: "Purpur",
  leaf: "Leaf",
  pufferfish: "Pufferfish",
  divinemc: "DivineMC",
  leaves: "Leaves",
  folia: "Folia",
  canvas: "Canvas",
  spigot: "Spigot",
  sponge_vanilla: "SpongeVanilla",
  fabric: "Fabric",
  quilt: "Quilt",
  neoforge: "NeoForge",
  forge: "Forge",
  arclight_neoforge: "Arclight NeoForge",
  arclight_forge: "Arclight Forge",
  arclight_fabric: "Arclight Fabric",
  mohist: "Mohist",
  youer: "Youer",
  sponge_neo: "SpongeNeo",
  sponge_forge: "SpongeForge",
  vanilla: "Minecraft",
};
/** Name of the mark in `LoaderIcon`: the first word is the project. */
export const softwareIcon = (s: Software) => s.split("_")[0]!;
/** Whose mods it runs. */
const LOADER: Partial<Record<Software, "Fabric" | "Quilt" | "NeoForge" | "Forge">> = {
  fabric: "Fabric",
  arclight_fabric: "Fabric",
  quilt: "Quilt",
  neoforge: "NeoForge",
  arclight_neoforge: "NeoForge",
  youer: "NeoForge",
  sponge_neo: "NeoForge",
  forge: "Forge",
  arclight_forge: "Forge",
  mohist: "Forge",
  sponge_forge: "Forge",
};
export const softwareName = (s: Software) => SOFTWARE[s];
export const versionName = (s: Pick<ServerView, "software" | "mcVersion">) => `${softwareName(s.software)} ${s.mcVersion}`;
/** What somebody has to have to join: plugins stay on the server, mods do not. */
export const playersNeed = (s: Pick<ServerView, "software" | "mcVersion">) =>
  hasMods(s.software) ? t("hosting.needMods", { version: s.mcVersion, loader: LOADER[s.software]! }) : `Minecraft ${s.mcVersion}`;
export const hasMods = (s: Software) => s in LOADER;
export const takes = (s: Software): "plugins" | "mods" | "both" | "nothing" =>
  s === "vanilla" ? "nothing" : !hasMods(s) ? "plugins" : ["fabric", "quilt", "neoforge", "forge"].includes(s) ? "mods" : "both";
export const LOADER_SOFTWARE = ["fabric", "quilt", "neoforge", "forge"] as const satisfies readonly Software[];
/** The kind of server that runs the mods of an instance. */
export const softwareOf = (i: Instance | undefined): Software | undefined => LOADER_SOFTWARE.find((s) => s === i?.loader?.kind);

export const ACTIVE: ServerPhase[] = ["starting", "running", "stopping"];
export const isActive = (s: { status: HostStatus }) => ACTIVE.includes(s.status.phase);
export const isRunning = (s: { status: HostStatus }) => s.status.phase === "running";
/** Work on the files of a server: installing, copying, backing up. */
export const fileTask = (id: string) => taskFor(id, "hosting.files.");
/** The start in progress. It says what it waits for: Java, or the world. */
export const startTask = (id: string) => taskFor(id, "hosting.start");

export function stateOf(s: ServerView): { tone?: Status; live?: boolean; text: string } {
  const p = s.status.phase;
  if (p === "not_installed") return fileTask(s.id) ? { tone: "accent", live: true, text: t("hosting.phase_installing") } : { tone: "warn", text: t("hosting.phase_notInstalled") };
  if (p === "running") return { tone: "ok", live: true, text: t("hosting.phase_running") };
  if (p === "crashed") return s.status.restartAt ? { tone: "warn", live: true, text: t("hosting.phase_restarting") } : { tone: "danger", text: t("hosting.phase_crashed") };
  if (p === "stopped") return { text: t("hosting.phase_stopped") };
  return { tone: "warn", live: true, text: t(`hosting.phase_${p}`) };
}

/** `14:05`, or with the day when that was not today. */
export function clock(ms: number): string {
  const time = new Intl.DateTimeFormat(language(), { timeStyle: "short" }).format(ms);
  return new Date(ms).toDateString() === new Date().toDateString() ? time : `${date(ms)}, ${time}`;
}

const MB = 1024 * 1024;
/** Memory sizes in the unit people compare them in. */
export const memory = (mb: number) => {
  const gb = mb / 1024;
  return `${new Intl.NumberFormat(language(), { maximumFractionDigits: gb < 10 ? 1 : 0 }).format(gb)} GB`;
};
export const memoryOf = (bytes: number) => memory(bytes / MB);

export const blockOf = (s: Pick<ServerView, "id" | "icon">) => (s.icon?.startsWith("block:") ? s.icon.slice(6) : defaultBlock(s.id));
export const HostIcon = (props: { server: Pick<ServerView, "id" | "icon">; size: number }) => <Block name={blockOf(props.server)} seed={props.server.id} size={props.size} />;

/** The face of a player. The core draws one of its own for players it does not know. */
export function Face(props: { uuid?: string | null; name: string; size: number }) {
  const [picture, setPicture] = createSignal<"wait" | "here" | "none">("wait");
  createEffect(on(createMemo(() => props.uuid), () => setPicture("wait"), { defer: true }));
  return (
    <span class="hst-face" data-picture={picture() === "here" ? "" : undefined} style={{ width: `${props.size}px`, height: `${props.size}px`, "font-size": `${props.size * 0.44}px` }} aria-hidden="true">
      <Show when={picture() !== "here"}>{props.name.replace(/^[.*]/, "").charAt(0).toUpperCase()}</Show>
      <Show when={props.uuid && picture() !== "none"}>
        <img
          class="head"
          src={assetUrl(`/head/${encodeURIComponent(props.uuid!)}?s=64`)}
          width={props.size}
          height={props.size}
          alt=""
          decoding="async"
          onLoad={() => setPicture("here")}
          onError={() => setPicture("none")}
        />
      </Show>
    </span>
  );
}

// ---- talking to the core -----------------------------------------------------------------------

/** Tasks fail with plain data; everything that shows errors expects an `ApiError`. */
export const asError = (e: unknown): Error => (e instanceof Error ? e : e && typeof e === "object" && "code" in e ? new ApiError(e as never) : new Error(String(e)));

export async function done(info: TaskInfo): Promise<TaskInfo> {
  try {
    return await waitTask(info);
  } catch (e) {
    throw asError(e);
  }
}

/** Start a background method, wait for it and return what it produced. */
export async function run<M extends Method>(method: M, params: Params<M>): Promise<Yields<M>> {
  return (await done((await callRaw(method, params)) as TaskInfo)).result as Yields<M>;
}

/** What the core asks for before it goes on: `consent`, `acceptRisk`, `allowOlder`. */
export const needs = (e: unknown): string | undefined => (e instanceof ApiError ? (e.details as { needs?: string } | null)?.needs : undefined);

// ---- tunnels -------------------------------------------------------------------------------------
// One list for every page, kept fresh by events.

const [tunnels, setTunnels] = createSignal<Record<string, TunnelStatus>>({});
export const tunnelKey = (x: TunnelTarget) => x.server ?? `:${x.port}`;
export const tunnelOf = (x: TunnelTarget): TunnelStatus | undefined => tunnels()[tunnelKey(x)];
/** Worlds that were opened from inside the game and are shared right now. */
export const worldTunnels = () => Object.values(tunnels()).filter((x) => !x.server);

export function forgetTunnel(x: TunnelTarget) {
  setTunnels(({ [tunnelKey(x)]: _, ...rest }) => rest);
}

export function useTunnels() {
  const off = onEvent((e) => {
    if (e.type !== "custom" || e.topic !== "tunnel") return;
    const s = e.payload as TunnelStatus;
    if (s.phase === "closed") forgetTunnel(s);
    else setTunnels((m) => ({ ...m, [tunnelKey(s)]: s }));
  });
  onCleanup(off);
  call("tunnels.status").then((l) => setTunnels(Object.fromEntries(l.filter((s) => s.phase !== "closed").map((s) => [tunnelKey(s), s]))), toastError);
}

// ---- actions ------------------------------------------------------------------------------------

/**
 * Resolves as soon as the server is on its way. Why it did not come up is shown by the page, from
 * the state of the server; only what the state does not say becomes a message.
 */
export async function startServer(s: Pick<ServerView, "id">) {
  const info = await call("hosting.start", { server: s.id });
  void done(info).catch((e) => {
    if (e instanceof ApiError && (e.details as { failure?: unknown } | null)?.failure) return;
    toastError(e);
  });
}

export async function stopServer(s: ServerView): Promise<boolean> {
  const n = s.status.players.length;
  if (n && !(await confirm({ title: t("hosting.stopTitle", { name: s.name }), body: t("hosting.stopBody", { count: n }), confirm: t("common.stop"), icon: "circle-stop" }))) return false;
  void done(await call("hosting.stop", { server: s.id })).catch(toastError);
  return true;
}

export async function restartServer(s: ServerView) {
  const n = s.status.players.length;
  if (n && !(await confirm({ title: t("hosting.restartTitle", { name: s.name }), body: t("hosting.restartBody", { count: n }), confirm: t("hosting.restart"), icon: "rotate-cw" }))) return;
  void done(await call("hosting.restart", { server: s.id })).catch((e) => {
    if (!(e instanceof ApiError && (e.details as { failure?: unknown } | null)?.failure)) toastError(e);
  });
}

export async function killServer(s: ServerView) {
  const yes = await confirm({ title: t("hosting.killTitle", { name: s.name }), body: t("hosting.killBody"), confirm: t("hosting.kill"), tone: "danger", icon: "power" });
  if (yes) await call("hosting.kill", { server: s.id });
}

export async function renameServer(s: ServerView) {
  const name = await prompt({ title: t("hosting.renameTitle"), label: t("hosting.name"), value: s.name, confirm: t("common.rename") });
  if (name && name !== s.name) await call("hosting.update", { server: s.id, name });
}

/** Text of a question that reacts to something. Built by the dialog itself, so that it is also cleaned up with it. */
export const body = (make: () => JSX.Element) => make as unknown as JSX.Element;

async function duplicateServer(s: ServerView) {
  const name = await prompt({ title: t("hosting.duplicateTitle"), label: t("hosting.name"), value: `${s.name} 2`, confirm: t("common.duplicate") });
  if (!name) return;
  const made = await run("hosting.duplicate", { server: s.id, name });
  toast({ tone: "ok", title: t("hosting.duplicated", { name: made.name }), action: { label: t("common.open"), run: () => navigate(serverPath(made.id)) } });
}

export async function deleteServer(s: ServerView) {
  const backups = await call("hosting.backups", { server: s.id }).catch(() => []);
  const [too, setToo] = createSignal(false);
  const yes = await confirm({
    title: t("hosting.deleteTitle", { name: s.name }),
    confirm: t("shell.moveToTrash"),
    tone: "danger",
    icon: "trash-2",
    body: body(() => (
      <div class="col">
        <p>{t("hosting.deleteBody")}</p>
        <Show when={backups.length}>
          <div class="row" onClick={() => setToo(!too())}>
            <Checkbox checked={too()} onChange={setToo} label={t("hosting.deleteBackupsToo", { count: backups.length })} />
            <span>{t("hosting.deleteBackupsToo", { count: backups.length })}</span>
          </div>
        </Show>
      </div>
    )),
  });
  if (!yes) return;
  const gone = await toTrash("hosting.delete", { server: s.id, withBackups: too() });
  if (!gone) return;
  if (pathname().startsWith(serverPath(s.id))) navigate(HOME, { replace: true });
  toast({ tone: "ok", title: t("hosting.deleted", { name: s.name }), body: gone.permanent ? undefined : t("hosting.inTrash") });
}

/** Open the game on this server, from the computer it runs on. */
export const joinServer = (s: ServerView) =>
  chooseInstance({ name: s.name, address: s.port === 25565 ? "localhost" : `localhost:${s.port}`, versions: [s.mcVersion], recommended: s.mcVersion, modded: hasMods(s.software) && !s.fromInstance, instances: s.fromInstance ? [s.fromInstance] : [] });

export function serverMenu(s: ServerView, o: { open?: boolean } = {}): MenuEntry[] {
  const active = isActive(s);
  const busy = active || !!fileTask(s.id);
  const ready = s.status.phase !== "not_installed";
  return [
    o.open !== false && { label: t("common.open"), icon: "arrow-right", onSelect: () => navigate(serverPath(s.id)) },
    isRunning(s) && { label: t("hosting.join"), icon: "play", onSelect: () => joinServer(s) },
    active
      ? { label: t("common.stop"), icon: "circle-stop", disabled: s.status.phase === "stopping", onSelect: () => stopServer(s) }
      : { label: t("hosting.start"), icon: "power", disabled: busy || !ready, onSelect: () => startServer(s) },
    isRunning(s) && { label: t("hosting.restart"), icon: "rotate-cw", onSelect: () => restartServer(s) },
    active && { label: t("hosting.kill"), icon: "circle-x", tone: "danger", onSelect: () => killServer(s) },
    { separator: true },
    { label: t("common.rename"), icon: "pencil", onSelect: () => renameServer(s) },
    { label: t("common.duplicate"), icon: "copy", disabled: busy || !ready, onSelect: () => duplicateServer(s) },
    { label: t("common.openFolder"), icon: "folder-open", onSelect: () => call("hosting.openFolder", { server: s.id }) },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", disabled: busy, onSelect: () => deleteServer(s) },
  ];
}

// ---- pieces ---------------------------------------------------------------------------------------

export async function copyAddress(address: string) {
  await copyText(address);
  toast({ tone: "ok", title: t("servers.addressCopied"), body: t("hosting.addressHint") });
}

/** Start or stop, whatever makes sense now. */
export function PowerButton(props: { server: ServerView; size?: "s" | "m" | "l"; class?: string }) {
  const s = () => props.server;
  const phase = () => s().status.phase;
  return (
    <Show
      when={isActive(s()) || s().status.restartAt}
      fallback={
        <Button class={props.class} size={props.size} tone={phase() === "crashed" && s().status.failure ? "neutral" : "primary"} icon="power" disabled={phase() === "not_installed" || !!fileTask(s().id)} onClick={() => startServer(s())}>
          {t("hosting.start")}
        </Button>
      }
    >
      <Button class={props.class} size={props.size} icon="circle-stop" busy={phase() === "stopping"} onClick={async () => void (await stopServer(s()))}>
        {phase() === "stopping" ? t("hosting.phase_stopping") : t("common.stop")}
      </Button>
    </Show>
  );
}

export const TAB_ICON: Record<Tab, IconName> = { console: "square-terminal", players: "users", settings: "sliders-horizontal", content: "puzzle", backups: "history", friends: "user-plus" };
