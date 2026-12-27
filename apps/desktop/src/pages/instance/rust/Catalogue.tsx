// The catalogue of Rust Edition: pictures, search, categories, and one button.
import { createEffect, createSignal, For, on, Show } from "solid-js";
import { remoteImage } from "../../../api/client";
import type { HorizonHit, HorizonKind, HorizonSort } from "../../../api/types";
import { ago, compact, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate, query, setQuery } from "../../../lib/router";
import { RemoteIcon } from "../../../ui/art";
import { Button, Checkbox, Empty, ErrorNote, Icon, SearchField, Segmented, Select, Skeleton, tooltip } from "../../../ui/kit";
import { useInst } from "../data";
import { AddButton } from "./AddButton";
import { dayOf, KINDS } from "./model";

const PAGE = 48;
const SORTS: HorizonSort[] = ["popular", "updated", "name"];

/** Categories are single English words, and new ones appear without asking. */
export function categoryName(id: string) {
  const key = `rust.cat_${id}`;
  const known = t(key);
  return known === key ? id.charAt(0).toUpperCase() + id.slice(1).replace(/[-_]/g, " ") : known;
}

export default function Catalogue() {
  const d = useInst();
  const [count, setCount] = createSignal(PAGE);
  const kind = () => (KINDS.find((k) => k.id === query().get("kind"))?.id ?? "mod") as HorizonKind;
  const category = () => query().get("cat") ?? "";
  const sort = () => SORTS.find((s) => s === query().get("sort")) ?? "popular";
  const text = () => query().get("q") ?? "";
  // Everything that shows works, unless somebody asks for the rest too.
  const everything = () => query().get("all") === "1";
  createEffect(on([kind, category, sort, text, everything], () => setCount(PAGE), { defer: true }));
  const page = useQuery(
    "horizon.search",
    () => ({ instance: d.id, query: text(), kind: kind(), sort: sort(), readyOnly: !everything(), limit: count(), ...(category() ? { category: category() } : {}) }),
    { debounce: 160 },
  );
  return (
    <div class="rust">
      <div class="rust-head">
        <Button tone="ghost" icon="arrow-left" onClick={() => navigate(d.at("mods"))}>
          {t("rust.mine")}
        </Button>
        <SearchField fieldClass="grow" value={text()} placeholder={t("rust.search")} aria-label={t("rust.search")} onInput={(q: string) => setQuery({ q: q || null })} />
        <Select value={sort()} label={t("rust.sort")} icon="arrow-up-down" options={SORTS.map((s) => ({ value: s, label: t(`rust.sort_${s}`) }))} onChange={(s) => setQuery({ sort: s === "popular" ? null : s })} />
      </div>
      <Segmented value={kind()} label={t("rust.kinds")} options={KINDS.map((k) => ({ value: k.id, label: t(`rust.kind_${k.id}`), icon: k.icon }))} onChange={(k) => setQuery({ kind: k === "mod" ? null : k, cat: null })} />
      <Show when={(page()?.categories.length ?? 0) > 1 || category()}>
        <div class="rust-cats" role="group" aria-label={t("rust.categories")}>
          <button type="button" class="chip" aria-pressed={!category()} onClick={() => setQuery({ cat: null })}>
            {t("rust.catAll")}
          </button>
          <For each={page()?.categories.slice(0, 14)}>
            {(c) => (
              <button type="button" class="chip" aria-pressed={category() === c.id} onClick={() => setQuery({ cat: category() === c.id ? null : c.id })}>
                {categoryName(c.id)}
                <span class="num muted">{c.count}</span>
              </button>
            )}
          </For>
        </div>
      </Show>
      <Show when={kind() === "mod"}>
        <button type="button" class="row gap-s rust-all" onClick={() => setQuery({ all: everything() ? null : "1" })}>
          <Checkbox checked={everything()} label={t("rust.showAll")} onChange={(v) => setQuery({ all: v ? "1" : null })} />
          <span>{t("rust.showAll")}</span>
        </button>
      </Show>
      <Show when={page.error()}>
        <ErrorNote error={page.error()} retry={page.refetch} />
      </Show>
      <Show
        when={page()}
        fallback={
          <Show when={!page.error()}>
            <div class="rust-grid">
              <For each={Array.from({ length: 6 })}>{() => <Skeleton h="246px" r="18px" />}</For>
            </div>
          </Show>
        }
      >
        <Show
          when={page()!.items.length}
          fallback={
            <Empty
              icon="search"
              title={t("rust.nothing")}
              actions={
                <Show when={!everything() && kind() === "mod"}>
                  <Button icon="search" onClick={() => setQuery({ all: "1" })}>
                    {t("rust.searchAll")}
                  </Button>
                </Show>
              }
            >
              {t("rust.nothingBody")}
            </Empty>
          }
        >
          <div class="rust-grid">
            <For each={page()!.items}>{(h) => <Tile hit={h} />}</For>
          </div>
          <Show when={page()!.total > page()!.items.length}>
            <Button style={{ "align-self": "center" }} busy={page.loading()} onClick={() => void setCount(count() + PAGE)}>
              {t("rust.more", { count: page()!.total - page()!.items.length })}
            </Button>
          </Show>
        </Show>
      </Show>
    </div>
  );
}

function Tile(props: { hit: HorizonHit }) {
  const d = useInst();
  const h = () => props.hit;
  return (
    <article class="rust-tile" data-part="result">
      <button type="button" class="rust-open" aria-label={h().name} onClick={() => navigate(d.at(`mods/about/${encodeURIComponent(h().id)}`))} />
      <span class="rust-shot">
        <Show when={remoteImage(h().picture, 480)} fallback={<RemoteIcon url={h().icon} name={h().name} size={72} />}>
          {(p) => <img src={p()} alt="" loading="lazy" decoding="async" onError={(e) => (e.currentTarget.style.visibility = "hidden")} />}
        </Show>
        <Show when={h().fit === "checked"}>
          <span class="rust-maybe" ref={(el) => tooltip(el, () => t("rust.maybeHint"))}>
            {t("rust.maybe")}
          </span>
        </Show>
      </span>
      <span class="rust-tile-name">
        <Show when={h().picture}>
          <RemoteIcon url={h().icon} name={h().name} size={34} />
        </Show>
        <span class="grow">
          <b class="truncate">{h().name}</b>
          <span class="muted truncate rust-small">{t("rust.by", { name: h().authors.join(", ") })}</span>
        </span>
      </span>
      <span class="soft clamp-2 rust-tile-about">{h().summary}</span>
      <span class="rust-tile-foot">
        <span class="muted rust-small num" ref={(el) => tooltip(el, () => t("rust.downloads"))}>
          <Icon name="download" size={14} /> {compact(h().downloads)}
        </span>
        <Show when={h().updated}>
          <span class="muted rust-small rust-date">{ago(dayOf(h().updated!))}</span>
        </Show>
        <span class="grow" />
        <AddButton hit={h()} size="s" />
      </span>
    </article>
  );
}
