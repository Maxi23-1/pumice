// Public servers from open directories.
import { createEffect, createMemo, createSignal, For, on, onCleanup, Show } from "solid-js";
import { call, callRaw, remoteImage } from "../../api/client";
import type { ListedServer, ServerQuery, ServerRegion, ServerSearch, ServerSort } from "../../api/types";
import { openExternal } from "../../lib/files";
import { ago, compact, language, num, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { query, setQuery } from "../../lib/router";
import { instances } from "../../lib/state";
import { Badge, Button, Dialog, Empty, ErrorNote, Icon, type MenuEntry, openMenu, Popover, SearchField, Select, Skeleton, Spinner, Switch, tooltip } from "../../ui/kit";
import { compareVersions, openDialog, pretty } from "../worlds/shared";
import { addServer, chooseInstance, copyAddress, type JoinInfo } from "./dialogs";
import { Latency, MotdView, ping, publicAddress, statusOf } from "./shared";

// The core fills every field; only the shape for requests is partial.
type Listed = Required<ListedServer>;
/** Every address in one spelling, to notice the same server in a later page. */
const addressesOf = (s: Listed) => [s.address, ...s.aliases].map((a) => a.toLowerCase().replace(/\.?(:25565)?$/, ""));
const REGIONS: ServerRegion[] = ["us_east", "us_west", "south_america", "europe", "russia", "middle_east", "asia", "australia"];
const LANGS = ["en", "es", "pt", "fr", "de", "it", "pl", "nl", "ru", "uk", "tr", "ar", "zh", "ja", "ko", "vi", "id", "cs", "sv"];
const SORTS: ServerSort[] = ["relevance", "players", "popular", "newest"];
/** Shown first; the rest is behind "More". */
const TOP = ["survival-mode", "smp", "skyblock", "minigames", "pvp", "creative-mode", "roleplay", "pokemon"];
const tagName = (id: string) => (t(`servers.tag_${id}`) === `servers.tag_${id}` ? pretty(id.replace(/-mode$/, "")) : t(`servers.tag_${id}`));
const langName = (id: string) => {
  try {
    return new Intl.DisplayNames([language()], { type: "language" }).of(id) ?? id;
  } catch {
    return id;
  }
};
const list = (k: string) => (query().get(k) ?? "").split(",").filter(Boolean);

export default function Find() {
  const sources = useQuery("serverlist.sources");
  const sourceName = (id: string) => sources()?.find((s) => s.id === id)?.name ?? id;
  const [versions, setVersions] = createSignal<string[]>([]);
  void callRaw("versions.list")
    .then((v) => (Array.isArray(v) ? v : ((v as { versions?: unknown[] }).versions ?? [])) as { id: string; kind: string }[])
    .then((v) => setVersions(v.filter((x) => x.kind === "release").map((x) => x.id)))
    .catch(() => {});
  const known = createMemo(() => {
    const own = [...new Set(instances().map((i) => i.mcVersion))].filter((v) => compareVersions(v, v) === 0).sort((a, b) => compareVersions(b, a) ?? 0);
    return { own, rest: versions().filter((v) => !own.includes(v)) };
  });

  const [text, setText] = createSignal(query().get("q") ?? "");
  const q = createMemo<ServerQuery>(() => {
    const p = query();
    return {
      text: p.get("q") ?? "",
      versions: list("version"),
      tags: list("tags"),
      region: (p.get("region") as ServerRegion) || null,
      language: p.get("lang") || null,
      minPlayers: p.get("busy") ? 10 : null,
      modded: p.get("mods") === "yes" ? true : p.get("mods") === "no" ? false : null,
      cracked: p.get("cracked") === "1",
      sort: (p.get("sort") as ServerSort) || "relevance",
      sources: list("from"),
    };
  });

  const [found, setFound] = createSignal<Listed[]>();
  const [last, setLast] = createSignal<ServerSearch>();
  const [error, setError] = createSignal<unknown>();
  const [busy, setBusy] = createSignal(false);
  /** What is shown answers an older question. */
  const [old, setOld] = createSignal(false);
  let page = 0;
  let ticket = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const load = async (more = false) => {
    const mine = ++ticket;
    setBusy(true);
    setOld(!more);
    try {
      page = more ? page + 1 : 0;
      const before = more ? (found() ?? []) : [];
      const seen = new Set(before.flatMap(addressesOf));
      const ask = { ...q(), page };
      let shown: string[] = [];
      let have: string[] = [];
      // Each list is shown as soon as it answers, joined with the ones that came before.
      for (;;) {
        const r = await call("serverlist.search", { ...ask, have });
        if (mine !== ticket) return;
        setError();
        setLast(r);
        const fresh = (r.servers as Listed[]).filter((s) => !addressesOf(s).some((a) => seen.has(a)));
        if (fresh.length || !r.pending.length) {
          // What people may already be reading keeps its place. An order by numbers stays an order.
          if (ask.sort === "relevance" || ask.sort === "newest") {
            const place = (s: Listed) => (shown.includes(s.id) ? shown.indexOf(s.id) : shown.length);
            fresh.sort((a, b) => place(a) - place(b));
          }
          shown = fresh.map((s) => s.id);
          setFound([...before, ...fresh]);
          setOld(false);
        }
        if (!r.pending.length) break;
        have = r.sources.map((s) => s.source);
      }
    } catch (e) {
      if (mine === ticket) setError(e);
    } finally {
      if (mine === ticket) setBusy(false);
    }
  };
  createEffect(
    on(
      () => JSON.stringify(q()),
      (_, prev) => {
        clearTimeout(timer);
        timer = setTimeout(() => void load(), prev === undefined ? 0 : 200);
      },
    ),
  );
  onCleanup(() => (clearTimeout(timer), ticket++));

  const toggleTag = (id: string) => setQuery({ tags: (q().tags!.includes(id) ? q().tags!.filter((x) => x !== id) : [...q().tags!, id]).join(",") });
  const allTags = createMemo(() => [...new Set((sources() ?? []).flatMap((s) => s.tags))].filter((x) => x !== "offline-mode").sort((a, b) => tagName(a).localeCompare(tagName(b))));
  const topTags = () => [...TOP.filter((x) => allTags().includes(x)), ...q().tags!.filter((x) => !TOP.includes(x))];
  const [more, setMore] = createSignal(false);
  const [anchor, setAnchor] = createSignal<HTMLElement>();
  const [tagFilter, setTagFilter] = createSignal("");
  const filtered = () => ["q", "version", "tags", "region", "lang", "busy", "mods", "cracked", "from"].some((k) => query().get(k));
  const reset = () => {
    setText("");
    setQuery({ q: null, version: null, tags: null, region: null, lang: null, busy: null, mods: null, cracked: null, from: null });
  };
  const broken = () => last()?.sources.filter((s) => s.error) ?? [];

  return (
    <div class="wl">
      <div class="wl-tools">
        <SearchField
          value={text()}
          onInput={(v) => {
            setText(v);
            setQuery({ q: v });
          }}
          placeholder={t("servers.findPlaceholder")}
          fieldClass="wl-search"
        />
        <Select icon="arrow-down-up" label={t("worlds.sort")} value={q().sort!} onChange={(v) => setQuery({ sort: v === "relevance" ? null : v })} options={SORTS.map((v) => ({ value: v, label: t(`servers.sort_${v}`) }))} />
      </div>
      <div class="sv-filters">
        <div class="sv-chips" role="group" aria-label={t("servers.kind")}>
          <For each={topTags()}>
            {(id) => (
              <button type="button" class="chip" aria-pressed={q().tags!.includes(id)} onClick={() => toggleTag(id)}>
                {tagName(id)}
              </button>
            )}
          </For>
          <button type="button" class="chip" ref={setAnchor} aria-haspopup="dialog" aria-expanded={more()} onClick={() => setMore(!more())}>
            <Icon name="plus" />
            {t("servers.moreKinds")}
          </button>
          <Popover open={more()} onClose={() => setMore(false)} anchor={anchor()}>
            <div style={{ padding: "2px 2px 6px" }}>
              <SearchField size="s" value={tagFilter()} onInput={setTagFilter} placeholder={t("common.filter")} />
            </div>
            <For each={allTags().filter((x) => tagName(x).toLowerCase().includes(tagFilter().toLowerCase()))} fallback={<div class="menu-title">{t("common.noResults")}</div>}>
              {(id) => (
                <button type="button" class="menu-item" role="menuitemcheckbox" aria-checked={q().tags!.includes(id)} onClick={() => toggleTag(id)}>
                  <span class="truncate">{tagName(id)}</span>
                  <Show when={q().tags!.includes(id)}>
                    <span class="end">
                      <Icon name="check" />
                    </span>
                  </Show>
                </button>
              )}
            </For>
          </Popover>
        </div>
        <div class="row wrap gap-s">
          <Select
            size="s"
            icon="box"
            label={t("servers.version")}
            value={q().versions![0] ?? ""}
            onChange={(v) => setQuery({ version: v })}
            options={[
              { value: "", label: t("servers.anyVersion") },
              ...known().own.map((v) => ({ value: v, label: v, group: t("servers.yourVersions") })),
              ...known().rest.map((v) => ({ value: v, label: v, group: t("servers.allVersions") })),
            ]}
          />
          <Select size="s" icon="map-pin" label={t("servers.region")} value={q().region ?? ""} onChange={(v) => setQuery({ region: v })} options={[{ value: "", label: t("servers.anyRegion") }, ...REGIONS.map((v) => ({ value: v as string, label: t(`servers.region_${v}`) }))]} />
          <Select size="s" icon="languages" label={t("servers.language")} value={q().language ?? ""} onChange={(v) => setQuery({ lang: v })} options={[{ value: "", label: t("servers.anyLanguage") }, ...LANGS.map((v) => ({ value: v, label: langName(v) }))]} />
          <Select
            size="s"
            icon="puzzle"
            label={t("servers.mods")}
            value={query().get("mods") ?? ""}
            onChange={(v) => setQuery({ mods: v })}
            options={[
              { value: "", label: t("servers.mods_any") },
              { value: "no", label: t("servers.mods_no") },
              { value: "yes", label: t("servers.mods_yes") },
            ]}
          />
          <Show when={(sources()?.length ?? 0) > 1}>
            <Select size="s" icon="database" label={t("servers.source")} value={q().sources![0] ?? ""} onChange={(v) => setQuery({ from: v })} options={[{ value: "", label: t("servers.anySource") }, ...sources()!.map((s) => ({ value: s.id, label: s.name }))]} />
          </Show>
          <label class="row gap-s sv-toggle">
            <Switch checked={!!query().get("busy")} label={t("servers.busy")} onChange={(v) => setQuery({ busy: v ? "1" : null })} />
            {t("servers.busy")}
          </label>
          <label class="row gap-s sv-toggle">
            <Switch checked={!!q().cracked} label={t("servers.cracked")} onChange={(v) => setQuery({ cracked: v ? "1" : null })} />
            {t("servers.cracked")}
          </label>
          <Show when={filtered()}>
            <Button size="s" tone="ghost" icon="x" onClick={reset}>
              {t("servers.clearFilters")}
            </Button>
          </Show>
        </div>
      </div>

      <Show when={error()}>{(e) => <ErrorNote error={e()} retry={() => load()} />}</Show>
      <For each={broken()}>{(s) => <p class="hint">{t("servers.sourceDown", { name: sourceName(s.source) })}</p>}</For>

      <Show
        when={found()}
        fallback={
          <Show when={!error()}>
            <div class="sv-grid">
              <For each={Array.from({ length: 8 })}>{() => <Skeleton h="168px" r="var(--p-radius-l)" />}</For>
            </div>
          </Show>
        }
      >
        <div class="sv-grid" data-old={old() ? "" : undefined}>
          <For each={found()}>{(s) => <Card server={s} name={sourceName} />}</For>
        </div>
        <Show when={busy() && last()?.pending.length}>
          <p class="hint row gap-s" role="status">
            <Spinner size={15} />
            {t("servers.stillAsking", { names: last()!.pending.map(sourceName).join(", ") })}
          </p>
        </Show>
        <Show when={!found()!.length && !busy() && !error()}>
          <Empty
            icon="search"
            title={t("servers.noneTitle")}
            actions={
              <Show when={filtered()}>
                <Button onClick={reset}>{t("servers.clearFilters")}</Button>
              </Show>
            }
          >
            {t("servers.noneBody")}
          </Empty>
        </Show>
        <Show when={last()?.more && !error()}>
          <Button class="sv-more" onClick={() => load(true)}>
            {t("servers.loadMore")}
          </Button>
        </Show>
      </Show>

      <footer class="sv-about">
        <p>{t("servers.aboutSources")}</p>
        <For each={sources()}>
          {(s) => (
            <button type="button" onClick={() => openExternal(s.website)}>
              {s.name}
              <Icon name="external-link" size={13} />
            </button>
          )}
        </For>
      </footer>
    </div>
  );
}

const join = (s: Listed): JoinInfo => ({ name: s.name, address: s.address, versions: s.versions, versionName: s.versionName, recommended: s.recommendedVersion, modded: s.modded, pack: s.pack });
/** Some lists know the continent and nothing more. */
const PLACES = [...REGIONS, "north_america", "africa"] as string[];
const place = (s: Listed) => (s.region && PLACES.includes(s.region) ? t(`servers.region_${s.region}`) : s.country && s.country.length > 2 ? s.country : "");

function RemoteLogo(props: { server: Listed; size: number }) {
  const [bad, setBad] = createSignal(false);
  return (
    <span class="tile-icon sv-icon" style={{ width: `${props.size}px`, height: `${props.size}px` }}>
      <Show when={props.server.icon && !bad()} fallback={<b style={{ "font-size": `${props.size * 0.4}px` }}>{props.server.name.trim().charAt(0).toUpperCase()}</b>}>
        <img src={remoteImage(props.server.icon, props.size * 2)} width={props.size} height={props.size} alt="" loading="lazy" decoding="async" onError={() => setBad(true)} />
      </Show>
    </span>
  );
}

function Card(props: { server: Listed; name: (id: string) => string }) {
  const s = props.server;
  const details = () => openDialog((close) => <Details server={s} name={props.name} close={close} />);
  const menu = (): MenuEntry[] => [
    { label: t("servers.join"), icon: "play", onSelect: () => chooseInstance(join(s)) },
    { label: t("common.details"), icon: "info", onSelect: details },
    { label: t("servers.copyAddress"), icon: "clipboard", onSelect: () => copyAddress(s.address) },
    { label: t("servers.saveToList"), icon: "bookmark", disabled: !instances().length, onSelect: () => addServer({ name: s.name, address: s.address }) },
    { separator: true },
    { label: t("servers.seeOn", { name: props.name(s.source) }), icon: "external-link", onSelect: () => openExternal(s.sourceUrl) },
    !!s.website && { label: t("servers.website"), icon: "globe", onSelect: () => openExternal(s.website!) },
  ];
  const onLists = () => t("servers.onLists", { names: [s.source, ...s.alsoOn].map(props.name).join(", ") });
  return (
    <article class="card sv-card" data-part="server-card" onContextMenu={(e) => openMenu(e, menu())}>
      <button type="button" class="wl-open" aria-label={s.name} onClick={details} />
      <div class="row">
        <RemoteLogo server={s} size={48} />
        <div class="grow">
          <b class="truncate sv-title">{s.name}</b>
          <span class="muted wl-small truncate" style={{ display: "block" }}>
            <Show when={s.players != null} fallback={t("servers.playersUnknown")}>
              <span class="dot" data-tone="ok" style={{ display: "inline-block", "margin-inline-end": "6px" }} />
              {t("servers.playing", { n: compact(s.players!) })}
            </Show>
            {place(s) ? ` · ${place(s)}` : ""}
          </span>
        </div>
        <Show when={s.alsoOn.length}>
          <span class="sv-lists" role="img" aria-label={onLists()} ref={(el) => tooltip(el, onLists)}>
            <Icon name="layers" size={14} />
            {s.alsoOn.length + 1}
          </span>
        </Show>
      </div>
      <p class="clamp-2 soft">{s.description || s.motd || publicAddress(s.address)}</p>
      <div class="sv-foot">
        <div class="sv-tags">
          <Show when={s.modded}>
            <Badge tone="accent" icon="puzzle">
              {s.pack ? t("servers.modpack") : t("servers.modded")}
            </Badge>
          </Show>
          <For each={s.tags.filter((x) => TOP.includes(x)).concat(s.tags.filter((x) => !TOP.includes(x) && x !== "modded")).slice(0, s.modded ? 2 : 3)}>{(x) => <Badge>{tagName(x)}</Badge>}</For>
        </div>
        <Button size="s" tone="soft" icon="play" onClick={() => chooseInstance(join(s))}>
          {t("servers.join")}
        </Button>
      </div>
    </article>
  );
}

function Details(props: { server: Listed; name: (id: string) => string; close: () => void }) {
  const s = props.server;
  ping(s.address);
  const status = () => statusOf(s.address);
  const facts = () =>
    [
      [t("servers.address"), publicAddress(s.address)],
      [t("servers.version"), s.versions.length ? s.versions.slice(0, 8).join(", ") : (status()?.version ?? s.versionName ?? "").replace(/§./g, "")],
      [t("servers.region"), place(s)],
      [t("servers.language"), s.languages.map(langName).join(", ")],
      [t("servers.players"), s.players == null ? "" : t("servers.playersOf", { n: num(status()?.players?.online ?? s.players), max: num(status()?.players?.max ?? s.maxPlayers ?? 0) })],
      [t("servers.otherAddresses"), s.aliases.slice(0, 4).map(publicAddress).join(", ")],
      [t("servers.listedOn"), s.alsoOn.length ? [s.source, ...s.alsoOn].map(props.name).join(", ") : ""],
      [t("servers.checked"), s.checkedAt ? ago(s.checkedAt) : ""],
    ].filter((f) => f[1]);
  return (
    <Dialog
      open
      width={620}
      title={s.name}
      onClose={props.close}
      footer={
        <>
          <Button icon="clipboard" onClick={() => copyAddress(s.address)}>
            {t("servers.copyAddress")}
          </Button>
          <Button icon="bookmark" disabled={!instances().length} onClick={() => (props.close(), addServer({ name: s.name, address: s.address }))}>
            {t("common.save")}
          </Button>
          <Button tone="primary" icon="play" onClick={() => (props.close(), chooseInstance(join(s)))}>
            {t("servers.join")}
          </Button>
        </>
      }
    >
      <div class="col gap-l">
        <div class="row">
          <RemoteLogo server={s} size={64} />
          <div class="grow">
            <Show when={status()} fallback={<Skeleton h="52px" r="var(--p-radius-s)" />}>
              <Show when={status()!.online} fallback={<span class="sv-off"><Icon name="wifi-off" size={16} />{t("servers.notAnswering")}</span>}>
                <MotdView motd={status()!.motd} />
              </Show>
            </Show>
          </div>
          <Show when={status()?.online}>
            <Latency ms={status()!.latencyMs} />
          </Show>
        </div>
        <Show when={s.description}>
          <p class="soft selectable" style={{ "white-space": "pre-line", "overflow-wrap": "anywhere" }}>
            {s.description}
          </p>
        </Show>
        <dl class="sv-facts">
          <For each={facts()}>
            {([k, v]) => (
              <div>
                <dt>{k}</dt>
                <dd class="selectable">{v}</dd>
              </div>
            )}
          </For>
        </dl>
        <div class="sv-tags">
          <For each={s.tags}>{(x) => <Badge>{tagName(x)}</Badge>}</For>
        </div>
        <div class="row wrap gap-s">
          <Button size="s" tone="ghost" icon="external-link" onClick={() => openExternal(s.sourceUrl)}>
            {t("servers.seeOn", { name: props.name(s.source) })}
          </Button>
          <Show when={s.website}>
            <Button size="s" tone="ghost" icon="globe" onClick={() => openExternal(s.website!)}>
              {t("servers.website")}
            </Button>
          </Show>
        </div>
      </div>
    </Dialog>
  );
}
