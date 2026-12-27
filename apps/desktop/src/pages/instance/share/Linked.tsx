// This instance comes from a pack, or follows somebody: what is new there, and how to let go.
import { createMemo, createSignal, For, Show } from "solid-js";
import { ApiError, call } from "../../../api/client";
import type { Keep, PackLink } from "../../../api/types";
import { copyText, openExternal } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { gameOf, runTask, taskFor } from "../../../lib/state";
import { Badge, Button, Callout, confirm, Dialog, errorText, Icon, MenuButton, Segmented, Select, Skeleton, toast } from "../../../ui/kit";
import { useInst } from "../data";
import { sourceName } from "../parts";
import type { PackChanges } from "./types";

const host = (url: string) => {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
};
/** Mods and packs have names people know. The rest is only counted. */
const known = (p: string) => /^(mods|plugins|resourcepacks|shaderpacks|datapacks)\//.test(p);
const fileName = (p: string) => p.split("/").pop()!.replace(/\.(jar|zip)$/, "");

export function Linked(props: { pack: PackLink }) {
  const d = useInst();
  const follows = () => props.pack.followUrl;
  const catalogue = () => !follows() && !!props.pack.projectId && ["modrinth", "curseforge"].includes(props.pack.provider);
  const news = useQuery("packs.checkUpdate", () => (!!follows() || catalogue()) && { instance: d.id });
  const status = useQuery("packs.status", () => ({ instance: d.id }), { on: (e) => e.type === "contentChanged" && e.instance === d.id });
  const [target, setTarget] = createSignal<{ version?: string }>();
  const problem = () => news.error() ?? news()?.followed?.error;
  const next = () => (follows() ? (news()?.followed?.hasUpdate ? { label: news()!.followed!.newVersion ?? "" } : undefined) : news()?.latest ? { id: news()!.latest!.id, label: news()!.latest!.number } : undefined);
  const busy = () => taskFor(d.id, "packs.") ?? taskFor(d.id, "share.");
  const missing = () => status()?.needsManual ?? [];

  const letGo = async () => {
    const ok = await confirm({
      title: t(follows() ? "share.unfollowTitle" : "share.unlinkTitle"),
      body: t("share.unlinkBody"),
      confirm: t(follows() ? "share.unfollow" : "share.unlink"),
      icon: "unlink",
    });
    if (!ok) return;
    await call("packs.unlink", { instance: d.id });
    toast({ tone: "ok", title: t("share.unlinked") });
  };
  const search = async () => {
    const r = await call("packs.resolveManual", { instance: d.id });
    await status.refetch();
    toast(r.remaining.length ? { tone: "info", title: t("share.found", { count: r.resolved.length }), body: t("share.stillMissing", { count: r.remaining.length }) } : { tone: "ok", title: t("share.foundAll") });
  };
  return (
    <section class="card sh-linked">
      <header>
        <span class="sh-way-icon">
          <Icon name={follows() ? "radio" : "package"} size={24} />
        </span>
        <div class="grow">
          <h3>{follows() ? t("share.follows", { name: props.pack.name }) : t("share.isPack", { name: props.pack.name })}</h3>
          <p class="soft">
            {[props.pack.version && t("share.versionIs", { v: props.pack.version }), follows() ? host(follows()!) : catalogue() ? sourceName(props.pack.provider) : t("share.once")].filter(Boolean).join(" · ")}
          </p>
        </div>
        <Show when={(follows() || catalogue()) && !problem()}>
          <Show when={news()} fallback={<Skeleton w="110px" h="28px" r="99px" />}>
            <Show when={next()} fallback={<Badge tone="ok" icon="check">{t("share.upToDate")}</Badge>}>
              {(n) => (
                <Button tone="primary" icon="arrow-up" busy={!!busy()} disabled={!!gameOf(d.id)} onClick={() => void setTarget({ version: n().id })}>
                  {n().label ? t("share.updateTo", { v: n().label }) : t("common.update")}
                </Button>
              )}
            </Show>
          </Show>
        </Show>
        <MenuButton
          tone="ghost"
          icon="ellipsis"
          tip={t("common.more")}
          align="end"
          items={() => [
            (!!follows() || catalogue()) && { label: t("share.checkNow"), icon: "refresh-cw", onSelect: news.refetch },
            catalogue() && !!news()?.versions.length && { label: t("share.otherVersion"), icon: "history", disabled: !!gameOf(d.id), onSelect: () => setTarget({ version: props.pack.versionId ?? undefined }) },
            !!follows() && { label: t("share.copyAddress"), icon: "copy", onSelect: async () => (await copyText(follows()!), toast({ tone: "ok", title: t("common.copied") })) },
            { label: t(follows() ? "share.unfollow" : "share.unlink"), icon: "unlink", onSelect: letGo },
          ]}
        />
      </header>
      <Show when={problem()}>
        {(e) => {
          const x = () => errorText(e() instanceof ApiError ? e() : new ApiError(e() as never));
          return (
            <Callout tone="warn" title={t("share.noNews")} actions={<Button size="s" onClick={news.refetch}>{t("common.retry")}</Button>}>
              {[x().title, x().hint].filter(Boolean).join(". ")}
            </Callout>
          );
        }}
      </Show>
      <Show when={missing().length}>
        <div class="sh-missing">
          <b>{t("share.missing", { count: missing().length })}</b>
          <span class="soft">{t("share.missingBody")}</span>
          <ul>
            <For each={missing().slice(0, 12)}>
              {(f) => (
                <li>
                  <span class="grow truncate">{f.name}</span>
                  <Show when={f.pageUrl}>
                    {(u) => (
                      <Button size="s" iconEnd="external-link" onClick={() => openExternal(u())}>
                        {t("share.openPage")}
                      </Button>
                    )}
                  </Show>
                </li>
              )}
            </For>
          </ul>
          <Button icon="scan-search" onClick={search}>
            {t("share.lookAgain")}
          </Button>
        </div>
      </Show>
      <Show when={status()?.modified.length}>
        <p class="sh-note">
          <Icon name="pencil" size={17} /> {t("share.youChanged", { count: status()!.modified.length })}
        </p>
      </Show>
      <Show when={target()}>
        {(x) => (
          <Changes
            follows={!!follows()}
            version={x().version}
            versions={follows() ? [] : (news()?.versions ?? []).map((v) => ({ value: v.id, label: v.number }))}
            close={() => setTarget()}
            done={() => (setTarget(), void news.refetch(), void status.refetch())}
          />
        )}
      </Show>
    </section>
  );
}

/** First what would happen, then the button that does it. */
function Changes(props: { follows: boolean; version?: string; versions: { value: string; label: string }[]; close: () => void; done: () => void }) {
  const d = useInst();
  const [version, setVersion] = createSignal(props.version);
  const [keep, setKeep] = createSignal<Record<string, Keep>>({});
  const [plan, setPlan] = createSignal<PackChanges>();
  const [error, setError] = createSignal<unknown>();
  const run = (dryRun: boolean) =>
    (props.follows ? runTask("share.syncFollowed", { instance: d.id, dryRun, keep: keep() }) : runTask("packs.update", { instance: d.id, version: version() ?? null, dryRun, keep: keep() })) as Promise<PackChanges>;
  let ticket = 0;
  const look = async () => {
    const mine = ++ticket;
    setPlan();
    setError();
    try {
      const p = await run(true);
      if (mine === ticket) setPlan(p);
    } catch (e) {
      if (mine === ticket) setError(e);
    }
  };
  void look();
  const parts = createMemo(() => {
    const p = plan();
    if (!p) return [];
    return [
      { id: "updated", icon: "arrow-up" as const, items: p.updated.map((u) => u.path) },
      { id: "added", icon: "plus" as const, items: p.added },
      { id: "removed", icon: "minus" as const, items: p.removed },
    ].filter((g) => g.items.length);
  });
  const apply = async () => {
    const r = await run(false);
    props.done();
    toast({ tone: "ok", title: t("share.updated", { name: d.inst().name }), body: r.needsManual?.length ? t("share.stillMissing", { count: r.needsManual.length }) : t("share.updatedBody") });
  };
  const why = () => errorText(error() instanceof ApiError ? error() : new ApiError(error() as never));
  return (
    <Dialog
      open
      onClose={props.close}
      width={600}
      title={t("share.changesTitle")}
      footer={
        <>
          <Button onClick={props.close}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="check" disabled={!plan() || (!parts().length && !plan()!.conflicts.length)} onClick={apply}>
            {t("share.apply")}
          </Button>
        </>
      }
    >
      <Show when={props.versions.length}>
        <Select label={t("share.version")} value={version()} options={props.versions} onChange={(v) => (setVersion(v), void look())} />
      </Show>
      <Show when={error()}>
        <Callout tone="danger" title={why().title} actions={<Button size="s" onClick={look}>{t("common.retry")}</Button>}>
          {why().hint}
        </Callout>
      </Show>
      <Show when={plan()} fallback={<Show when={!error()}><p class="soft" role="status">{t("share.comparing")}</p><Skeleton h="110px" r="12px" /></Show>}>
        {(p) => (
          <div class="sh-changes">
            <Show when={!parts().length && !p().conflicts.length}>
              <p class="soft">{t("share.noChanges")}</p>
            </Show>
            <For each={parts()}>
              {(g) => (
                <div>
                  <h4>
                    <Icon name={g.icon} size={17} /> {t(`share.will_${g.id}`, { count: g.items.length })}
                  </h4>
                  <ul>
                    <For each={g.items.filter(known)}>{(i) => <li class="truncate">{fileName(i)}</li>}</For>
                    <Show when={g.items.some((i) => !known(i))}>
                      <li class="muted">{t("share.settingsFiles", { count: g.items.filter((i) => !known(i)).length })}</li>
                    </Show>
                  </ul>
                </div>
              )}
            </For>
            <Show when={p().conflicts.length}>
              <h4>
                <Icon name="git-compare" size={17} /> {t("share.decide")}
                <Show when={p().conflicts.length > 3}>
                  <button type="button" class="ins-link" onClick={() => setKeep(Object.fromEntries(p().conflicts.map((c) => [c.path, "mine" as Keep])))}>
                    {t("share.allMine")}
                  </button>
                  <button type="button" class="ins-link" onClick={() => setKeep(Object.fromEntries(p().conflicts.map((c) => [c.path, "pack" as Keep])))}>
                    {t("share.allTheirs")}
                  </button>
                </Show>
              </h4>
              <For each={p().conflicts}>
                {(c) => (
                  <div class="sh-conflict">
                    <div class="grow">
                      <b class="truncate">{fileName(c.path)}</b>
                      <span class="muted">{t(`share.conflict_${c.kind}`)}</span>
                    </div>
                    <Segmented
                      label={fileName(c.path)}
                      value={keep()[c.path] ?? c.kept}
                      options={[
                        { value: "mine" as Keep, label: t("share.mine") },
                        { value: "pack" as Keep, label: t("share.theirs") },
                      ]}
                      onChange={(v) => setKeep({ ...keep(), [c.path]: v })}
                    />
                  </div>
                )}
              </For>
            </Show>
            <Show when={p().kept.length}>
              <p class="muted">{t("share.keptYours", { count: p().kept.length })}</p>
            </Show>
          </div>
        )}
      </Show>
    </Dialog>
  );
}
