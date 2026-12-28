import { createEffect, createMemo, createSignal, For, type JSX, Match, on, onCleanup, onMount, Show, Switch } from "solid-js";
import { Portal } from "solid-js/web";
import { call, remoteImage } from "../../api/client";
import type { Channel, Dependency, GalleryImage, Instance, Project as ProjectData, SearchHit, Version, VersionList } from "../../api/types";
import { copyText, openExternal } from "../../lib/files";
import { ago, bytes, compact, date, t } from "../../lib/i18n";
import { type Query, useQuery } from "../../lib/query";
import { navigate, query, segments, setQuery } from "../../lib/router";
import { instanceById } from "../../lib/state";
import { RemoteIcon } from "../../ui/art";
import { LoaderIcon } from "../../ui/loader-icon";
import { Badge, Button, Callout, Dialog, Empty, ErrorNote, Icon, type IconName, MenuButton, Select, Skeleton, Spinner, Tabs, toast, tooltip, VirtualList } from "../../ui/kit";
import { away, Card, type CardContext, projectPath, sourceName } from "./cards";
import { isFavorite, loadFavorites, toggleFavorite } from "./favorites";
import { about, add, BasketBar, createFromPack, InstallHost, InstancePick, type Lookup, progressOf, removeFrom, toggleIn, useInstalled, Working } from "./install";
import { categoryName, compareVersions, goesInside, loaderNames, modLoaders, rowHeight, RUST, shaderWeight, tagsOf, versionRange } from "./model";
import { Notes } from "./Notes";
import { Rich } from "./Rich";
import { search } from "./search";
import { ahead, StoreSwitch } from "./stores";
import "./discover.css";

export default function Page() {
  // Every project is a fresh page, also when one links to another.
  const id = createMemo(() => (segments()[0] === "project" && segments()[2] ? `${segments()[1]}/${segments()[2]}` : undefined));
  return (
    <Show when={id()} keyed>
      {(key) => <ProjectPage provider={key.slice(0, key.indexOf("/"))} id={key.slice(key.indexOf("/") + 1)} />}
    </Show>
  );
}

const TABS = ["about", "versions", "gallery", "deps"] as const;
type Tab = (typeof TABS)[number];

function ProjectPage(props: { provider: string; id: string }) {
  const { provider, id } = props;
  const project = useQuery("content.project", () => ({ provider, projectId: id }));
  const hit = () => project()?.hit;
  const inside = () => !!hit() && goesInside(hit()!.kind);
  const chosen = () => query().get("instance") ?? undefined;
  const inst = createMemo(() => (inside() ? instanceById(chosen()) : undefined));
  const versions = useQuery("content.versions", () => (hit() ? { provider, projectId: hit()!.projectId, kind: hit()!.kind, instance: inst()?.id ?? null } : undefined), {
    on: (e) => e.type === "contentChanged" && e.instance === inst()?.id,
  });
  const installed = useInstalled(() => inst()?.id);
  const tab = () => (TABS.includes(query().get("tab") as Tab) ? (query().get("tab") as Tab) : "about");
  const ctx: CardContext = {
    get instance() {
      return inst()?.id;
    },
    installed: installed.find,
  };
  onMount(() => void loadFavorites());

  return (
    <div class="page" data-part="project">
      <Show when={!project.error()} fallback={<ErrorNote error={project.error()} retry={project.refetch} />}>
        <Show when={project()} fallback={<Loading />}>
          {(p) => (
            <>
              <Hero project={p()} actions={<Actions hit={p().hit} instance={inst()} versions={versions} installed={installed.find} />} />
              <Misfit hit={p().hit} instance={inst()} versions={versions} installed={installed.find} />
              <Show when={provider === RUST}>
                <RustNotes id={p().hit.projectId} instance={inst()?.id} />
              </Show>
              <StoreSwitch hit={p().hit} instance={inst()?.id} onPick={(to) => navigate(projectPath(to, inst()?.id))} />
              <Show when={p().hit.kind === "shaderpack" || p().hit.kind === "mod"}>
                <Notes kind={p().hit.kind} instance={inst()?.id} />
              </Show>
              <Tabs
                label={t("discover.tabs")}
                value={tab()}
                onChange={(v) => setQuery({ tab: v === "about" ? null : v })}
                tabs={[
                  { value: "about", label: t("discover.tab_about"), icon: "book-open" },
                  { value: "versions", label: t("discover.tab_versions"), icon: "layers", badge: <Show when={versions()}>{(v) => <Badge>{v().versions.length}</Badge>}</Show> },
                  ...(p().gallery.length ? [{ value: "gallery" as const, label: t("discover.tab_gallery"), icon: "images" as const, badge: <Badge>{p().gallery.length}</Badge> }] : []),
                  ...(p().hit.kind !== "world" && provider !== RUST ? [{ value: "deps" as const, label: t(p().hit.kind === "modpack" ? "discover.tab_depsPack" : "discover.tab_deps"), icon: "network" as const }] : []),
                ]}
              />
              <div class="proj">
                <Switch>
                  <Match when={tab() === "about"}>
                    <About project={p()} />
                  </Match>
                  <Match when={tab() === "versions"}>
                    <Versions hit={p().hit} instance={inst()} list={versions} installed={installed.find} />
                  </Match>
                  <Match when={tab() === "gallery"}>
                    <Gallery images={p().gallery} />
                  </Match>
                  <Match when={tab() === "deps"}>
                    <Needs hit={p().hit} list={versions} ctx={ctx} />
                  </Match>
                </Switch>
              </div>
            </>
          )}
        </Show>
      </Show>
      <BasketBar instance={inst()?.id} />
      <InstallHost />
    </div>
  );
}

function Loading() {
  return (
    <div aria-busy="true">
      <div class="proj-hero">
        <Skeleton w="96px" h="96px" r="22px" />
        <div class="grow col gap-s">
          <Skeleton w="38%" h="28px" />
          <Skeleton w="64%" />
          <Skeleton w="30%" h="12px" />
        </div>
      </div>
      <div class="col" style={{ "margin-top": "84px" }}>
        <Skeleton w="26%" h="22px" />
        <Skeleton w="82%" />
        <Skeleton w="76%" />
        <Skeleton w="60%" />
      </div>
    </div>
  );
}

function Hero(props: { project: ProjectData; actions: JSX.Element }) {
  const h = () => props.project.hit;
  const saved = () => isFavorite(h());
  return (
    <header class="proj-hero" style={h().color ? { "--tint": h().color! } : undefined}>
      <RemoteIcon url={h().iconUrl} name={h().title} size={96} />
      <div class="grow">
        <h1>{h().title}</h1>
        <p class="sum">{h().description}</p>
        <div class="facts">
          <span>
            <Icon name="user" size={15} />
            {h().author}
          </span>
          <Show when={h().downloads}>
            <span ref={(el) => tooltip(el, () => t("discover.downloads", { count: h().downloads }))}>
              <Icon name="download" size={15} />
              {compact(h().downloads)}
            </span>
          </Show>
          <Show when={h().follows}>
            <span ref={(el) => tooltip(el, () => t("discover.follows", { count: h().follows }))}>
              <Icon name="heart" size={15} />
              {compact(h().follows)}
            </span>
          </Show>
          <span ref={(el) => tooltip(el, () => t("discover.publishedAt", { when: date(h().createdAt) }))}>
            <Icon name="clock" size={15} />
            {t("discover.updatedAt", { when: ago(h().updatedAt) })}
          </span>
          <button type="button" class="disc-link" onClick={() => h().url && openExternal(h().url!)}>
            {sourceName(h().provider)}
            <Icon name="external-link" size={13} />
          </button>
        </div>
      </div>
      {props.actions}
      <Button tone="ghost" icon="bookmark" class="disc-save" data-on={saved() ? "" : undefined} style={{ opacity: 1 }} tip={saved() ? t("discover.unsave") : t("discover.saveLater")} onClick={() => toggleFavorite(h())} />
    </header>
  );
}

const byId = (l: VersionList | undefined, id: string | null | undefined) => l?.versions.find((v) => v.id === id);

interface Target {
  hit: SearchHit;
  instance: Instance | undefined;
  versions: Query<VersionList>;
  installed: Lookup;
}
/** A mod for another version crashes the game and a newer world does not open; a texture or a shader usually works. */
const isMisfit = (p: Target) => (p.hit.kind === "mod" || p.hit.kind === "world") && !!p.instance && !p.installed(p.hit) && !p.versions.loading() && !!p.versions() && !byId(p.versions(), p.versions()?.recommended);

/** One button and one line that always answer "what happens if I press this?". */
function Actions(props: Target) {
  const h = () => props.hit;
  const i = () => props.instance;
  const have = () => (i() ? props.installed(h()) : undefined);
  const best = () => byId(props.versions(), props.versions()?.recommended);
  const mine = () => {
    const it = have();
    return byId(props.versions(), it?.versionId ?? props.versions()?.installed) ?? (h().provider === RUST ? props.versions()?.versions.find((v) => v.number === it?.entry.version) : undefined);
  };
  // A new version of a map would be another world, next to the one that was played.
  const newer = () => (h().kind !== "world" && have() && best() && mine() && best()!.id !== mine()!.id && best()!.publishedAt > mine()!.publishedAt ? best() : undefined);
  const progress = () => progressOf(h().kind === "modpack" ? "" : i()?.id, h());
  const misfit = () => isMisfit(props);
  const swap = (id: string | undefined) => setQuery({ instance: id ?? null, world: null });
  return (
      <div class="proj-act" data-part="actions">
        <Switch>
          <Match when={away(h())}>
            <Button size="l" tone="primary" iconEnd="external-link" onClick={() => h().url && openExternal(h().url!)}>
              {t("discover.getOn", { site: sourceName(h().provider) })}
            </Button>
            <span class="why">{t(h().kind === "plugin" ? "discover.pluginNote" : "discover.opensBrowser")}</span>
          </Match>
          <Match when={h().kind === "modpack"}>
            <Button size="l" tone="primary" icon="plus" busy={progress() !== undefined} onClick={() => void createFromPack(h())}>
              {t("discover.createInstance")}
              <Show when={progress()}>
                <Working value={progress()} />
              </Show>
            </Button>
            <span class="why">{t("discover.packWhy")}</span>
          </Match>
          <Match when={!i()}>
            <Button size="l" tone="primary" icon="plus" onClick={() => void add(undefined, [h()])}>
              {t("discover.addToInstance")}
            </Button>
          </Match>
          <Match when={i()}>
            {(inst) => (
              <>
                <Switch
                  fallback={
                    <Show when={!misfit()}>
                      <div class="btn-group">
                        <Button ref={(el) => ahead(el, () => [inst().id, h()])} size="l" tone="primary" icon="plus" busy={progress() !== undefined} onClick={() => void add(inst().id, [h()])}>
                          {t("discover.addTo", { name: inst().name })}
                        </Button>
                        <InstancePick split value={inst().id} onChange={swap} items={[h()]} />
                      </div>
                    </Show>
                  }
                >
                  <Match when={newer()}>
                    {(v) => (
                      <Button size="l" tone="primary" icon="arrow-up" busy={progress() !== undefined} onClick={() => void add(inst().id, [{ ...h(), versionId: v().id }])}>
                        {t("discover.updateTo", { version: v().number })}
                      </Button>
                    )}
                  </Match>
                  <Match when={have()}>
                    <span class="disc-state" data-tone="ok" style={{ height: "48px", "font-size": "var(--p-text-l)" }}>
                      <Icon name="circle-check" />
                      {t("discover.haveIt", { name: inst().name })}
                    </span>
                  </Match>
                </Switch>
                <Show when={have() || misfit()}>
                  <InstancePick value={inst().id} onChange={swap} items={[h()]} />
                </Show>
                <Show when={have()}>
                  {(file) => (
                    <MenuButton
                      tone="ghost"
                      icon="ellipsis"
                      tip={t("common.more")}
                      align="start"
                      items={() => [
                        file().worlds
                          ? { label: t("discover.mapSee"), icon: "globe", onSelect: () => navigate(`/instance/${encodeURIComponent(inst().id)}/worlds`) }
                          : { label: t(file().entry.enabled ? "discover.turnOff" : "discover.turnOn"), icon: "power", onSelect: () => toggleIn(inst().id, file()) },
                        { label: t("common.remove"), icon: "trash-2", tone: "danger", onSelect: () => removeFrom(inst().id, file()) },
                      ]}
                    />
                  )}
                </Show>
                <span class="why">
                  <Show when={have()} fallback={<Show when={best()}>{(v) => `${v().number} · ${bytes(v().files.find((f) => f.primary)?.size ?? v().files[0]?.size ?? 0)}`}</Show>}>
                    {(file) => file().worlds?.join(", ") ?? t("discover.haveVersion", { version: mine()?.number || file().entry.version || "?" })}
                  </Show>
                </span>
              </>
            )}
          </Match>
        </Switch>
      </div>
  );
}

function Misfit(props: Target) {
  return (
      <Show when={isMisfit(props) && (props.hit.kind === "world" || modLoaders(props.instance!).length)}>
        <div class="disc-note">
          <Callout
            tone="warn"
            title={t("discover.notFor", { target: about(props.instance!) })}
            actions={
              <Show when={query().get("tab") !== "versions"}>
                <Button size="s" onClick={() => setQuery({ tab: "versions" })}>
                  {t("discover.seeVersions")}
                </Button>
              </Show>
            }
          >
            {t(props.hit.kind === "world" ? "discover.notForWorld" : "discover.notForHint")}
          </Callout>
        </div>
      </Show>
  );
}

/** What to know before adding something of Rust Edition. */
function RustNotes(props: { id: string; instance: string | undefined }) {
  const p = useQuery("horizon.project", () => ({ id: props.id, instance: props.instance ?? null }));
  return (
    <Show when={p()?.fullAccess || (props.instance && p()?.fit === "checked")}>
      <div class="disc-note col">
        <Show when={props.instance && p()!.fit === "checked"}>
          <Callout tone="info" title={t("rust.maybe")}>
            {t("rust.maybeHint")}
          </Callout>
        </Show>
        <Show when={p()!.fullAccess}>
          <Callout tone="warn" icon="shield-alert" title={t("rust.accessTitle")}>
            {t("rust.accessBody")}
          </Callout>
        </Show>
      </div>
    </Show>
  );
}

const hostOf = (url: string) => (URL.canParse(url) ? new URL(url).hostname : "");
const LINK_ICON: Record<string, IconName> = { source: "code", issues: "bug", wiki: "book-open", discord: "message-square", donate: "heart", website: "globe", other: "link" };

function About(props: { project: ProjectData }) {
  const h = () => props.project.hit;
  const licence = () => props.project.licenseName ?? h().license?.replace(/^LicenseRef-/, "").replace(/-/g, " ");
  const tags = () => {
    const w = h().kind === "shaderpack" ? shaderWeight(h().categories) : undefined;
    return [...(w ? [w] : []), ...tagsOf(h()).map((c) => categoryName(c))];
  };
  return (
    <div class="proj-cols">
      <Rich text={props.project.body} format={props.project.bodyFormat} />
      <aside class="proj-side">
        <div>
          <h3>{t("discover.worksWith")}</h3>
          <p>
            <b>{t(h().kind === "world" ? "discover.minecraftFrom" : "discover.minecraft", { versions: versionRange(h().gameVersions) })}</b>
          </p>
          <div class="row wrap gap-s" style={{ "margin-top": "9px" }}>
            <For each={loaderNames(h().loaders)}>{(l) => <Badge>{l}</Badge>}</For>
            <Show when={h().environment === "client" || h().environment === "server" || h().environment === "both"}>
              <Badge icon="monitor">{t(`discover.env_${h().environment}`)}</Badge>
            </Show>
          </div>
        </div>
        <Show when={tags().length}>
          <div>
            <h3>{t("discover.group_categories")}</h3>
            <div class="row wrap gap-s">
              <For each={tags()}>{(x) => <span class="disc-tag">{x}</span>}</For>
            </div>
          </div>
        </Show>
        <Show when={props.project.links.length}>
          <div>
            <h3>{t("discover.links")}</h3>
            <div class="proj-links">
              <For each={props.project.links}>
                {(l) => (
                  <button type="button" onClick={() => openExternal(l.url)} title={l.url}>
                    <Show when={l.kind === "discord" || /(^|\.)discord\.(gg|com)$/.test(hostOf(l.url))} fallback={<Icon name={LINK_ICON[l.kind] ?? "link"} />}>
                      <LoaderIcon name="discord" size={18} />
                    </Show>
                    <span class="truncate">
                      {t(`discover.link_${l.kind in LINK_ICON ? l.kind : "other"}`)}
                      <Show when={l.kind === "donate" && l.label !== "Other"}>
                        <span class="muted"> · {l.label}</span>
                      </Show>
                    </span>
                    <Icon name="external-link" class="away" />
                  </button>
                )}
              </For>
            </div>
          </div>
        </Show>
        <div>
          <h3>{t("discover.licence")}</h3>
          <p>
            <Show when={props.project.licenseUrl} fallback={licence() ?? t("discover.unknownLicence")}>
              {(u) => (
                <button type="button" class="disc-link" onClick={() => openExternal(u())}>
                  {licence() ?? t("discover.licence")}
                  <Icon name="external-link" size={13} />
                </button>
              )}
            </Show>
          </p>
          <Show when={h().openSource !== null}>
            <p class="muted row gap-s" style={{ "margin-top": "6px" }}>
              <Icon name={h().openSource ? "unlock" : "lock"} size={15} />
              {t(h().openSource ? "discover.openSource" : "discover.notOpen")}
            </p>
          </Show>
        </div>
        <Show when={props.project.team.length}>
          <div>
            <h3>{t("discover.madeBy")}</h3>
            <div class="proj-links">
              <For each={props.project.team.slice(0, 8)}>
                {(m) => (
                  <button type="button" disabled={!m.url} onClick={() => m.url && openExternal(m.url)}>
                    <Show when={remoteImage(m.avatarUrl, 64)} fallback={<span class="proj-face" />}>
                      {(src) => <img class="proj-face" src={src()} alt="" loading="lazy" onError={(e) => (e.currentTarget.style.visibility = "hidden")} />}
                    </Show>
                    <span class="truncate">
                      {m.name}
                      <Show when={m.role}>
                        <span class="muted"> · {m.role}</span>
                      </Show>
                    </span>
                  </button>
                )}
              </For>
            </div>
          </div>
        </Show>
      </aside>
    </div>
  );
}

// ---- versions ------------------------------------------------------------------------------

const sizeOf = (v: Version) => v.files.find((f) => f.primary)?.size ?? v.files[0]?.size ?? 0;
const RANK: Record<Channel, number> = { release: 0, beta: 1, alpha: 2 };

function Versions(props: { hit: SearchHit; instance: Instance | undefined; list: Query<VersionList>; installed: Lookup }) {
  const [game, setGame] = createSignal("");
  const [loader, setLoader] = createSignal("");
  const [channel, setChannel] = createSignal<Channel>("alpha");
  const [fitsOnly, setFitsOnly] = createSignal(true);
  const [open, setOpen] = createSignal<Version>();
  const l = () => props.list();
  const good = createMemo(() => new Set(l()?.compatible ?? []));
  const limited = () => !!props.instance && good().size > 0 && fitsOnly();
  const shown = createMemo(() =>
    (l()?.versions ?? []).filter(
      (v) => (!limited() || good().has(v.id)) && (!game() || v.gameVersions.includes(game())) && (!loader() || v.loaders.includes(loader())) && RANK[v.channel] <= RANK[channel()],
    ),
  );
  const games = createMemo(() => [...new Set((l()?.versions ?? []).flatMap((v) => v.gameVersions))].filter((v) => /^\d+(\.\d+)+$/.test(v)).sort((a, b) => compareVersions(b, a)));
  const loaders = createMemo(() => [...new Set((l()?.versions ?? []).flatMap((v) => v.loaders))]);
  const best = () => byId(l(), l()?.recommended);

  const why = () => {
    const b = best()!;
    const target = about(props.instance!);
    const newer = l()!.versions.find((v) => good().has(v.id) && v.publishedAt > b.publishedAt && v.channel !== "release");
    return [
      b.channel === "release" ? t("discover.whyStable", { target }) : t("discover.whyBeta", { target, channel: t(`discover.channel_${b.channel}`).toLowerCase() }),
      b.channel === "release" && newer ? t("discover.whyNewer", { channel: t(`discover.channel_${newer.channel}`).toLowerCase(), version: newer.number }) : "",
      l()!.installed === b.id ? t("discover.whyHave") : "",
    ]
      .filter(Boolean)
      .join(" ");
  };
  const get = (v: Version) => {
    const item = { ...props.hit, versionId: v.id };
    if (props.hit.kind === "modpack") void createFromPack(item);
    else void add(props.instance?.id, [item]);
  };
  const usable = () => props.hit.kind === "world" || (props.hit.downloadable && props.hit.provider !== RUST && props.hit.kind !== "plugin");

  return (
    <Show when={!props.list.error()} fallback={<div class="proj-best"><ErrorNote error={props.list.error()} retry={props.list.refetch} /></div>}>
      <Show when={props.instance && best()}>
        {(b) => (
          <div class="proj-best">
            <Callout tone="accent" icon="badge-check" title={t("discover.bestFor", { name: props.instance!.name, version: b().number })}>
              {why()}
            </Callout>
          </div>
        )}
      </Show>
      <div class="proj-tools">
        <Show when={props.instance && good().size}>
          <button type="button" class="chip" aria-pressed={fitsOnly()} onClick={() => setFitsOnly(!fitsOnly())}>
            <Icon name={fitsOnly() ? "check" : "x"} />
            {t("discover.fitsOnly", { name: props.instance!.name })}
          </button>
        </Show>
        <Select size="s" label={t("discover.version")} value={game()} onChange={setGame} options={[{ value: "", label: t("discover.allVersions") }, ...games().map((v) => ({ value: v, label: v }))]} />
        <Show when={loaders().length > 1}>
          <Select size="s" label={t("discover.loader")} value={loader()} onChange={setLoader} options={[{ value: "", label: t("discover.allLoaders") }, ...loaders().map((v) => ({ value: v, label: loaderNames([v])[0] ?? categoryName(v) }))]} />
        </Show>
        <Select
          size="s"
          label={t("discover.channel_release")}
          value={channel()}
          onChange={setChannel}
          options={[
            { value: "alpha", label: t("discover.allChannels") },
            { value: "beta", label: t("discover.withBeta") },
            { value: "release", label: t("discover.stableOnly") },
          ]}
        />
        <span class="grow" />
        <Show when={l()}>
          <span class="muted">{t("discover.versionsFrom", { count: shown().length })}</span>
        </Show>
      </div>
      <Show when={l()} fallback={<div class="list"><For each={[1, 2, 3, 4, 5]}>{() => <div class="list-row"><Skeleton w="34%" /></div>}</For></div>}>
        <Show when={shown().length} fallback={<Empty icon="layers" title={t("discover.noMatchVersions")} actions={<Button onClick={() => (setGame(""), setLoader(""), setChannel("alpha"), setFitsOnly(false))}>{t("discover.clearFilters")}</Button>} />}>
          <div class="list">
            <VirtualList items={shown()} rowHeight={Math.round(rowHeight("list", false) * 0.86)}>
              {(v) => (
                <div class="proj-ver" data-off={props.instance && !good().has(v.id) ? "" : undefined}>
                  <span class="dot" data-tone={v.channel === "release" ? "ok" : v.channel === "beta" ? "warn" : "danger"} ref={(el) => tooltip(el, () => t(`discover.channel_${v.channel}`))} />
                  <button type="button" class="grow" onClick={() => setOpen(v)}>
                    <b class="truncate">{v.number}</b>
                    <span class="muted truncate">{v.name}</span>
                  </button>
                  <span class="two">
                    <span class="truncate">{versionRange(v.gameVersions)}</span>
                    <span class="muted truncate">{loaderNames(v.loaders).join(", ")}</span>
                  </span>
                  <span class="muted" ref={(el) => tooltip(el, () => date(v.publishedAt))}>
                    {ago(v.publishedAt)}
                  </span>
                  <span class="muted num size">{bytes(sizeOf(v))}</span>
                  <span class="acts">
                    <Show when={v.id === l()!.installed} fallback={
                      <Show when={usable()} fallback={<Button size="s" tone="ghost" icon="external-link" tip={t("discover.website")} onClick={() => v.url && openExternal(v.url)} />}>
                        <Button size="s" tone={v.id === l()!.recommended ? "primary" : "neutral"} icon="plus" busy={progressOf(props.hit.kind === "modpack" ? "" : props.instance?.id, props.hit) !== undefined} onClick={() => get(v)}>
                          {t(props.hit.kind === "modpack" ? "common.install" : "common.add")}
                        </Button>
                      </Show>
                    }>
                      <span class="disc-state" data-tone="ok">
                        <Icon name="check" size={16} />
                        {t("discover.have")}
                      </span>
                    </Show>
                  </span>
                </div>
              )}
            </VirtualList>
          </div>
        </Show>
      </Show>
      <Show when={open()} keyed>
        {(v) => <VersionDialog hit={props.hit} version={v} usable={usable()} onClose={() => setOpen()} onGet={() => (setOpen(), get(v))} />}
      </Show>
    </Show>
  );
}

function VersionDialog(props: { hit: SearchHit; version: Version; usable: boolean; onClose: () => void; onGet: () => void }) {
  const v = () => props.version;
  const log = useQuery("content.changelog", () => ({ provider: v().provider, projectId: v().projectId, versionId: v().id }));
  const file = () => v().files.find((f) => f.primary) ?? v().files[0];
  return (
    <Dialog
      open
      width={680}
      title={v().number}
      onClose={props.onClose}
      footer={
        <>
          <Show when={file()?.sha1}>
            {(h) => (
              <Button tone="ghost" icon="fingerprint" tip={h()} onClick={() => void copyText(h()).then(() => toast({ tone: "ok", title: t("common.copied") }))}>
                {t("discover.copyHash")}
              </Button>
            )}
          </Show>
          <span class="grow" />
          <Show when={v().url}>
            {(u) => (
              <Button iconEnd="external-link" onClick={() => openExternal(u())}>
                {t("discover.website")}
              </Button>
            )}
          </Show>
          <Show when={props.usable}>
            <Button tone="primary" icon="plus" onClick={props.onGet}>
              {t(props.hit.kind === "modpack" ? "discover.installPack" : "discover.install")}
            </Button>
          </Show>
        </>
      }
    >
      <div class="col gap-l">
        <div class="row wrap gap-s">
          <Badge tone={v().channel === "release" ? "ok" : v().channel === "beta" ? "warn" : "danger"}>{t(`discover.channel_${v().channel}`)}</Badge>
          <Badge>{versionRange(v().gameVersions, 4)}</Badge>
          <For each={loaderNames(v().loaders)}>{(l) => <Badge>{l}</Badge>}</For>
          <span class="muted">
            {date(v().publishedAt)} · {bytes(sizeOf(v()))} · {t("discover.downloads", { count: v().downloads })}
          </span>
        </div>
        <Show when={file()}>
          {(f) => (
            <p class="muted mono selectable" style={{ "overflow-wrap": "anywhere" }}>
              {f().name}
            </p>
          )}
        </Show>
        <div>
          <h3 class="disc-sub">{t("discover.whatsNew")}</h3>
          <Switch fallback={<div class="col gap-s"><Skeleton w="70%" /><Skeleton w="85%" /><Skeleton w="50%" /></div>}>
            <Match when={log.error()}>
              <ErrorNote error={log.error()} retry={log.refetch} />
            </Match>
            <Match when={log()?.text.trim()}>
              <Rich text={log()!.text} format={log()!.format} />
            </Match>
            <Match when={log()}>
              <p class="muted">{t("discover.noChangelog")}</p>
            </Match>
          </Switch>
        </div>
      </div>
    </Dialog>
  );
}

// ---- pictures ------------------------------------------------------------------------------

function Gallery(props: { images: GalleryImage[] }) {
  const [at, setAt] = createSignal<number>();
  return (
    <>
      <div class="proj-gallery">
        <For each={props.images}>
          {(g, i) => (
            <button type="button" aria-label={t("discover.openPicture", { name: g.title || String(i() + 1) })} onClick={() => setAt(i())}>
              <span class="frame">
                <img src={remoteImage(g.url, 560)} alt="" loading="lazy" decoding="async" onError={(e) => (e.currentTarget.style.visibility = "hidden")} />
              </span>
              <span class="cap truncate">{g.title || t("discover.picture", { n: i() + 1 })}</span>
            </button>
          )}
        </For>
      </div>
      <Show when={at() !== undefined}>
        <Lightbox images={props.images} at={at()!} go={setAt} />
      </Show>
    </>
  );
}

function Lightbox(props: { images: GalleryImage[]; at: number; go: (n: number | undefined) => void }) {
  let el!: HTMLDivElement;
  const back = document.activeElement as HTMLElement | null;
  const g = () => props.images[props.at]!;
  const step = (d: number) => props.go((props.at + d + props.images.length) % props.images.length);
  const [ready, setReady] = createSignal(false);
  createEffect(on(() => props.at, () => setReady(false)));
  onMount(() => el.focus());
  onCleanup(() => back?.focus?.({ preventScroll: true }));
  const key = (e: KeyboardEvent) => {
    if (e.key === "Escape") props.go(undefined);
    else if (e.key === "ArrowRight") step(1);
    else if (e.key === "ArrowLeft") step(-1);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <Portal>
      <div ref={el} class="proj-light" role="dialog" aria-modal="true" aria-label={g().title || t("discover.tab_gallery")} tabindex={-1} onKeyDown={key} onClick={(e) => e.target === e.currentTarget && props.go(undefined)}>
        <Show when={props.images.length > 1} fallback={<span />}>
          <Button size="l" tone="ghost" icon="chevron-left" tip={t("discover.previous")} onClick={() => step(-1)} />
        </Show>
        <img src={remoteImage(g().fullUrl || g().url, 1920)} alt={g().title} style={{ opacity: ready() ? 1 : 0 }} onLoad={() => setReady(true)} onError={() => setReady(true)} />
        <Show when={!ready()}>
          <span class="wait">
            <Spinner size={30} />
          </span>
        </Show>
        <Show when={props.images.length > 1} fallback={<span />}>
          <Button size="l" tone="ghost" icon="chevron-right" tip={t("discover.next")} onClick={() => step(1)} />
        </Show>
        <div class="cap">
          <b>{g().title}</b>
          <p class="soft">{g().description}</p>
          <span class="muted num">
            {props.at + 1} / {props.images.length}
          </span>
        </div>
        <Button class="shut" icon="x" tip={t("common.close")} onClick={() => props.go(undefined)} />
      </div>
    </Portal>
  );
}

// ---- what it needs -------------------------------------------------------------------------

const MAX_NAMES = 24;

function Needs(props: { hit: SearchHit; list: Query<VersionList>; ctx: CardContext }) {
  const version = () => byId(props.list(), props.list()?.recommended) ?? props.list()?.versions.find((v) => v.channel === "release") ?? props.list()?.versions[0];
  const of = (kind: Dependency["kind"]) => (version()?.dependencies ?? []).filter((d) => d.kind === kind);
  const [cards, setCards] = createSignal<Record<string, SearchHit | null>>({});
  createEffect(
    on(version, (v) => {
      const ids = [...new Set((v?.dependencies ?? []).map((d) => d.projectId).filter((x): x is string => !!x))].slice(0, MAX_NAMES);
      for (const id of ids) {
        if (id in cards()) continue;
        call("content.project", { provider: v!.provider, projectId: id }).then(
          (p) => setCards((c) => ({ ...c, [id]: p.hit })),
          () => setCards((c) => ({ ...c, [id]: null })),
        );
      }
    }),
  );
  const users = createMemo(() =>
    props.hit.kind === "mod" ? search({ kind: "mod", query: "", dependsOn: props.hit.projectId, sort: "downloads", ...(props.ctx.instance ? { instance: props.ctx.instance, matchInstance: true } : {}) }, [props.hit.provider]) : undefined,
  );
  const Block = (p: { kind: Dependency["kind"]; title: string; hint?: string }) => (
    <Show when={of(p.kind).length}>
      <section class="section">
        <header>
          <h2>{p.title}</h2>
          <Show when={p.hint}>
            <span class="muted">{p.hint}</span>
          </Show>
        </header>
        <div class="list">
          <For each={of(p.kind).slice(0, p.kind === "embedded" ? 60 : 40)}>
            {(d) => {
              const card = () => (d.projectId ? cards()[d.projectId] : null);
              return (
                <Show when={card()} fallback={
                  <div class="list-row">
                    <Icon name="package" class="muted" />
                    <span class="grow truncate">
                      <Show when={d.projectId && !(d.projectId in cards()) && Object.keys(cards()).length < MAX_NAMES} fallback={d.name ?? t("common.unknown")}>
                        <Skeleton w="30%" />
                      </Show>
                    </span>
                    <Show when={d.url}>
                      {(u) => (
                        <Button size="s" tone="ghost" iconEnd="external-link" onClick={() => openExternal(u())}>
                          {t("discover.website")}
                        </Button>
                      )}
                    </Show>
                  </div>
                }>
                  {(h) => (
                    <div style={{ height: `${rowHeight("list", false)}px` }} class="disc-slot">
                      <Card hit={h()} ctx={props.ctx} view="list" />
                    </div>
                  )}
                </Show>
              );
            }}
          </For>
        </div>
      </section>
    </Show>
  );
  return (
    <Show when={props.list()} fallback={<div style={{ "padding-top": "22px" }}><Skeleton h="140px" r="var(--p-radius-l)" /></div>}>
      <Show when={version() && !of("required").length && props.hit.kind !== "modpack"}>
        <div class="proj-best">
          <Callout tone="ok" title={t("discover.needsNothing")}>
            {t("discover.needsNothingHint")}
          </Callout>
        </div>
      </Show>
      <Block kind="required" title={t("discover.needsThese")} hint={t("discover.addedAuto")} />
      <Block kind="optional" title={t("discover.optionalThese")} />
      <Block kind="incompatible" title={t("discover.clashes")} />
      <Block kind="embedded" title={t("discover.insideIt")} />
      <Show when={users() && (users()!.busy() || users()!.hits().length)}>
        <section class="section">
          <header>
            <h2>{t("discover.usedBy")}</h2>
            <span class="muted truncate">{t("discover.usedByHint", { name: props.hit.title })}</span>
            <span class="grow" />
            <Button size="s" tone="ghost" iconEnd="chevron-right" onClick={() => navigate(`/discover?needs=${encodeURIComponent(props.hit.slug)}&sort=downloads${props.ctx.instance ? `&instance=${encodeURIComponent(props.ctx.instance)}` : ""}`)}>
              {t("discover.seeAll")}
            </Button>
          </header>
          <div class="disc-grid" style={{ "grid-template-columns": "repeat(auto-fill, minmax(280px, 1fr))" }}>
            <For each={users()!.hits().slice(0, 9)} fallback={<For each={[1, 2, 3]}>{() => <Skeleton h="100%" r="var(--p-radius-l)" />}</For>}>
              {(h) => <Card hit={h} ctx={props.ctx} view="grid" />}
            </For>
          </div>
        </section>
      </Show>
    </Show>
  );
}
