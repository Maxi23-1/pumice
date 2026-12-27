// Changes to the content of an instance, with the questions and the way back that belong to them.
import { createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { ContentEntry, InstallItem, InstallOutcome, RemoveResult } from "../../api/types";
import { sayError, t } from "../../lib/i18n";
import { runTask, waitTask } from "../../lib/state";
import { toTrash } from "../../lib/trash";
import { Checkbox, confirm, toast, toastError } from "../../ui/kit";
import { ask } from "./ask";
import type { InstData } from "./data";
import { ImpactNote, lookAtWorlds } from "./impact";
import { EntryIcon } from "./parts";

/**
 * Read the list again and wait for it. `refetch` is not enough after a change: the event of that same
 * change starts another request, and the answer waited for is dropped in its favour.
 */
export async function reload(d: InstData) {
  d.content.set(await call("content.list", { instance: d.id }));
}

/** One thing by its name, several by their number. */
export const what = (count: number, name: string) => (count === 1 ? name : t("instance.someItems", { count }));

// A switch moves at once; the list catches up when the core has renamed the files.
const [pending, setPending] = createSignal<ReadonlyMap<string, boolean>>(new Map());
export const enabledNow = (id: string, e: ContentEntry) => pending().get(`${id}/${e.path}`) ?? e.enabled;
const mark = (id: string, paths: string[], on: boolean | undefined) =>
  setPending((m) => {
    const next = new Map(m);
    for (const p of paths) on === undefined ? next.delete(`${id}/${p}`) : next.set(`${id}/${p}`, on);
    return next;
  });

function EntryList(props: { d: InstData; list: ContentEntry[] }) {
  return (
    <div class="ins-mini-list">
      <For each={props.list}>
        {(e) => (
          <div class="row gap-s">
            <EntryIcon url={props.d.item(e.path)?.iconUrl} name={e.name} size={26} />
            <span class="truncate">{e.name}</span>
          </div>
        )}
      </For>
    </div>
  );
}

async function flip(d: InstData, paths: string[], enabled: boolean) {
  mark(d.id, paths, enabled);
  try {
    const r = await call("content.toggle", { instance: d.id, paths, enabled });
    await reload(d);
    return r;
  } finally {
    mark(d.id, paths, undefined);
  }
}

/** Switch files on or off. Asks first when mods or worlds would lose something they need. */
export async function toggle(d: InstData, entries: ContentEntry[], enabled: boolean) {
  let list = entries.filter((e) => e.enabled !== enabled);
  if (!list.length) return;
  const mods = list.filter((e) => e.kind === "mod");
  // The switch moves at once, also while the worlds are being checked.
  mark(d.id, list.map((e) => e.path), enabled);
  try {
    if (!enabled && mods.length) {
      const impact = lookAtWorlds(d, mods);
      const [r] = await Promise.all([call("content.remove", { instance: d.id, paths: list.map((e) => e.path), dryRun: true }), impact.settle(500)]);
      const need = r.neededBy.filter((e) => e.enabled && !list.some((x) => x.path === e.path));
      if (need.length || impact.worth()) {
        const a = await ask({
          title: t("instance.offTitle", { what: what(list.length, list[0]!.name) }),
          body: () => (
            <div class="col gap-l">
              <Show when={need.length}>
                <NeededBy d={d} list={need} why="instance.neededOff" />
              </Show>
              <ImpactNote d={d} impact={impact} />
            </div>
          ),
          answers: need.length
            ? [
                { id: "one", label: t("instance.onlyThis", { count: list.length }) },
                { id: "all", label: t("instance.offToo", { count: list.length + need.length }), tone: "primary" },
              ]
            : [{ id: "one", label: t("instance.offAnyway"), tone: "primary" }],
        });
        if (!a) return;
        if (a === "all") list = [...list, ...need];
      }
    }
    const paths = list.map((e) => e.path);
    await flip(d, paths, enabled);
    // One switch undoes itself; only bigger changes deserve a message.
    if (paths.length > 1)
      toast({
        tone: "ok",
        title: t(enabled ? "instance.switchedOn" : "instance.switchedOff", { count: paths.length }),
        action: { label: t("common.undo"), run: () => flip(d, paths, !enabled) },
      });
  } catch (e) {
    toastError(e);
  } finally {
    mark(d.id, list.map((e) => e.path), undefined);
  }
}

const NeededBy = (props: { d: InstData; list: ContentEntry[]; why: string }) => (
  <div class="col">
    <p>
      <b>{t("instance.needThis", { count: props.list.length })}</b>
      <br />
      <span class="soft">{t(props.why)}</span>
    </p>
    <EntryList d={props.d} list={props.list} />
  </div>
);

const itemOf = (e: ContentEntry): InstallItem => ({ provider: e.origin!.provider, projectId: e.origin!.projectId, versionId: e.origin!.versionId, kind: e.kind });

/** Put removed files back as they were. Only possible for those with a known origin. */
async function bringBack(d: InstData, entries: ContentEntry[]) {
  const r = await call("content.install", { instance: d.id, items: entries.map(itemOf), skipDependencies: true, force: true });
  if (r.task) await waitTask(r.task);
  await reload(d);
  const found = (e: ContentEntry) => d.content()?.find((i) => i.entry.sha1 === e.sha1)?.entry.path;
  const paths = (f: (e: ContentEntry) => boolean) => entries.filter(f).map(found).filter((p): p is string => !!p);
  const off = paths((e) => !e.enabled);
  const pinned = paths((e) => !!e.pinned);
  if (off.length) await call("content.toggle", { instance: d.id, paths: off, enabled: false });
  if (pinned.length) await call("content.pin", { instance: d.id, paths: pinned, pinned: true });
}

/** Whether these libraries are here because of the files that go. Others may have been chosen on purpose. */
function cameWith(d: InstData, paths: string[], libraries: ContentEntry[]): boolean {
  const g = d.graph();
  if (!g) return false;
  const reached = new Set(g.nodes.filter((n) => n.path && paths.includes(n.path)).map((n) => n.id));
  for (const id of reached) for (const e of g.edges) if (e.kind === "depends" && e.from === id) reached.add(e.to);
  return libraries.every((l) => g.nodes.some((n) => n.path === l.path && reached.has(n.id)));
}

export async function remove(d: InstData, entries: ContentEntry[]): Promise<boolean> {
  try {
    const paths = entries.map((e) => e.path);
    const mods = entries.filter((e) => e.kind === "mod");
    const impact = lookAtWorlds(d, mods);
    const plan = await call("content.remove", { instance: d.id, paths, dryRun: true });
    const need = plan.neededBy.filter((e) => e.enabled && !paths.includes(e.path));
    const local = entries.some((e) => !e.origin);
    const [also, setAlso] = createSignal(plan.orphans.length > 0 && cameWith(d, paths, plan.orphans));
    const a = await ask({
      title: t("instance.removeTitle", { what: what(entries.length, entries[0]!.name) }),
      body: () => (
        <div class="col gap-l">
          <Show when={need.length}>
            <NeededBy d={d} list={need} why="instance.neededRemove" />
          </Show>
          <ImpactNote d={d} impact={impact} />
          <Show when={plan.orphans.length}>
            <div class="col">
              <button type="button" class="row gap-s" onClick={() => setAlso(!also())}>
                <Checkbox checked={also()} onChange={(v) => setAlso(v)} label={t("instance.orphans", { count: plan.orphans.length })} />
                <span>{t("instance.orphans", { count: plan.orphans.length })}</span>
              </button>
              <EntryList d={d} list={plan.orphans} />
            </div>
          </Show>
          <p class="muted">{t(local ? "instance.removeLocal" : "instance.removeBody")}</p>
        </div>
      ),
      answers: [{ id: "ok", label: () => t(impact.lost() ? "instance.removeAnyway" : "common.remove"), tone: "danger", icon: "trash-2" }],
    });
    if (!a) return false;
    const gone = await toTrash<RemoveResult>("content.remove", { instance: d.id, paths, orphans: also() && plan.orphans.length > 0 });
    await reload(d);
    if (!gone) return false;
    const r = gone.result;
    const back = r.removed.filter((e) => e.origin);
    toast({
      tone: "ok",
      title: t("instance.removed", { what: what(r.removed.length, r.removed[0]?.name ?? "") }),
      ...(back.length === r.removed.length ? { action: { label: t("common.undo"), run: () => bringBack(d, back).catch(toastError) } } : { body: gone.permanent ? undefined : t("instance.inTrash") }),
    });
    return true;
  } catch (e) {
    toastError(e);
    return false;
  }
}

/** Install the newest versions, or the chosen ones, and offer the way back to the old ones. */
export async function update(d: InstData, paths: string[] = []) {
  const before = (d.content() ?? []).map((i) => i.entry);
  try {
    const out: InstallOutcome = await runTask("content.update", { instance: d.id, paths });
    await reload(d);
    void d.updates.refetch();
    const done = out.plan.steps.filter((s) => s.replaces);
    if (!out.installed.length) return void toast({ tone: "info", title: t("instance.upToDate") });
    toast({
      tone: "ok",
      title: t("instance.updated", { what: what(out.installed.length, out.installed[0]!.name) }),
      action: {
        label: t("common.undo"),
        run: async () => {
          try {
            for (const s of done) {
              const old = before.find((e) => e.path === s.replaces);
              const now = d.content()?.find((i) => i.entry.origin?.versionId === s.versionId)?.entry;
              if (old?.origin && now) await runTask("content.switchVersion", { instance: d.id, path: now.path, versionId: old.origin.versionId });
            }
            // Things that came along with the update are not needed by the old versions.
            const extra = out.plan.steps.filter((s) => !s.replaces).map((s) => d.content()?.find((i) => i.entry.origin?.versionId === s.versionId)?.entry.path);
            const gone = extra.filter((p): p is string => !!p);
            if (gone.length) await call("content.remove", { instance: d.id, paths: gone });
            toast({ tone: "ok", title: t("instance.undone") });
          } catch (e) {
            toastError(e);
          }
        },
      },
    });
  } catch (e) {
    toastError(e);
  }
}

export async function switchVersion(d: InstData, e: ContentEntry, versionId: string) {
  const old = e.origin!.versionId;
  const go = async (path: string, id: string) => {
    await runTask("content.switchVersion", { instance: d.id, path, versionId: id });
    await reload(d);
    return d.content()?.find((i) => i.entry.origin?.versionId === id)?.entry;
  };
  try {
    const now = await go(e.path, versionId);
    toast({
      tone: "ok",
      title: t("instance.switchedTo", { name: e.name, version: now?.version ?? "" }),
      ...(now ? { action: { label: t("common.undo"), run: () => go(now.path, old).catch(toastError) } } : {}),
    });
  } catch (err) {
    toastError(err);
  }
}

export async function pin(d: InstData, entries: ContentEntry[], pinned: boolean) {
  await call("content.pin", { instance: d.id, paths: entries.map((e) => e.path), pinned }).catch(toastError);
  await reload(d);
  void d.updates.refetch();
}

export async function addFiles(d: InstData, paths: string[]) {
  if (!paths.length) return;
  try {
    const list = await runTask("content.installFiles", { instance: d.id, paths });
    await reload(d);
    const ok = list.filter((f) => f.outcome === "installed");
    if (ok.length) toast({ tone: "ok", title: t("instance.added", { what: what(ok.length, ok[0]!.entry?.name ?? "") }) });
    for (const f of list.filter((x) => x.outcome === "failed")) toast({ tone: "danger", title: f.error ? sayError(f.error.message) : t("instance.addFailed"), body: f.error?.hint ? sayError(f.error.hint) : undefined });
    for (const f of list.filter((x) => x.outcome === "handoff")) {
      if (f.method === "worlds.import") {
        await runTask("worlds.import", { instance: d.id, source: f.path });
        toast({ tone: "ok", title: t("instance.worldAdded") });
      } else toast({ tone: "info", title: t("instance.packNeedsOwn"), body: t("instance.packNeedsOwnBody") });
    }
  } catch (e) {
    toastError(e);
  }
}

export async function identify(d: InstData, paths: string[] = []) {
  try {
    const r = await runTask("content.identify", { instance: d.id, paths });
    await reload(d);
    toast(
      r.identified.length
        ? { tone: "ok", title: t("instance.identified", { count: r.identified.length }), body: r.unknown.length ? t("instance.stillUnknown", { count: r.unknown.length }) : undefined }
        : { tone: "info", title: t("instance.notIdentified"), body: t("instance.notIdentifiedBody") },
    );
  } catch (e) {
    toastError(e);
  }
}

export async function confirmRepair() {
  return confirm({ title: t("instance.repairTitle"), body: t("instance.repairBody"), confirm: t("instance.repair"), icon: "wrench" });
}
