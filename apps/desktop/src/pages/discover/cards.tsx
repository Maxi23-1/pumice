// One result, as a row or as a tile. Both know the same tricks.
import { type Accessor, createMemo, For, Match, Show, Switch } from "solid-js";
import { remoteImage } from "../../api/client";
import type { SearchHit } from "../../api/types";
import { copyText, openExternal } from "../../lib/files";
import { ago, compact, t } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { RemoteIcon } from "../../ui/art";
import { Button, Checkbox, Icon, type MenuEntry, openMenu, tooltip } from "../../ui/kit";
import { isFavorite, toggleFavorite } from "./favorites";
import { add, canBasket, createFromPack, inBasket, type Lookup, progressOf, removeFrom, toggleBasket, Working, packWorld } from "./install";
import { categoryName, goesInside, loaderNames, RUST, shaderWeight, tagsOf } from "./model";
import { StoreMark, storeName } from "./store-mark";
import { ahead } from "./stores";

export interface CardContext {
  /** Where "Add" puts things. */
  instance: string | undefined;
  installed: Lookup;
  /** Icon-only actions, for narrow lists. */
  tight?: boolean;
}

export const sourceName = (id: string) => storeName(id) ?? categoryName(id);

export const projectPath = (h: { provider: string; projectId: string }, instance?: string) => {
  const world = packWorld(instance);
  const q = instance ? `?instance=${encodeURIComponent(instance)}${world ? `&world=${encodeURIComponent(world)}` : ""}` : "";
  return `/project/${encodeURIComponent(h.provider)}/${encodeURIComponent(h.projectId)}${q}`;
};

/** Only its own website can give it. For the rest, what a store does not hand out goes through the browser. */
export const away = (h: Pick<SearchHit, "kind" | "downloadable">) => h.kind === "plugin" || (h.kind === "modpack" && !h.downloadable);

export function act(h: SearchHit, ctx: CardContext) {
  if (away(h)) return h.url ? openExternal(h.url) : undefined;
  return h.kind === "modpack" ? createFromPack(h) : add(ctx.instance, [h]);
}

export function cardMenu(h: SearchHit, ctx: CardContext): MenuEntry[] {
  const have = ctx.installed(h);
  return [
    { label: t("common.open"), icon: "arrow-right", onSelect: () => navigate(projectPath(h, ctx.instance)) },
    !have && goesInside(h.kind) && (h.kind === "world" || h.provider === RUST)
      ? { label: t("common.add"), icon: "plus", onSelect: () => add(ctx.instance, [h]) }
      : !have && goesInside(h.kind) && { label: t("discover.reviewAdd"), icon: "plus", onSelect: () => add(ctx.instance, [h], { review: true }) },
    canBasket(h) && !have && { label: inBasket(h) ? t("discover.unpick") : t("discover.pick"), icon: inBasket(h) ? "square" : "square-check", onSelect: () => toggleBasket(h) },
    { label: isFavorite(h) ? t("discover.unsave") : t("discover.saveLater"), icon: "bookmark", onSelect: () => toggleFavorite(h) },
    { separator: true },
    !!h.url && { label: t("discover.openOn", { site: sourceName(h.provider) }), icon: "external-link", onSelect: () => openExternal(h.url!) },
    !!h.url && { label: t("discover.copyLink"), icon: "link", onSelect: () => copyText(h.url!) },
    have && !!ctx.instance && { separator: true },
    have && !!ctx.instance && { label: t("common.remove"), icon: "trash-2", tone: "danger", onSelect: () => removeFrom(ctx.instance!, have) },
  ];
}

/** Add, progress, added, or the way to the website. */
export function MainAction(props: { hit: SearchHit; ctx: CardContext; tight?: boolean }) {
  const h = () => props.hit;
  const have = () => props.ctx.installed(h());
  const progress = () => progressOf(h().kind === "modpack" ? "" : props.ctx.instance, h());
  return (
    <Switch
      fallback={
        <Button
          size="s"
          tone="soft"
          icon="plus"
          class="disc-add"
          ref={(el) => ahead(el, () => [h().kind === "modpack" ? undefined : props.ctx.instance, h()])}
          tip={props.tight ? t("common.add") : h().kind === "modpack" ? t("discover.packHint") : undefined}
          onClick={() => void act(h(), props.ctx)}
        >
          {props.tight ? undefined : h().kind === "modpack" ? t("common.install") : t("common.add")}
        </Button>
      }
    >
      <Match when={progress() !== undefined}>
        <span class="disc-state" role="status" aria-label={t("discover.adding")}>
          <Working value={progress()} />
        </span>
      </Match>
      <Match when={have()}>
        {(i) => (
          <span class="disc-state" data-tone="ok" ref={(el) => tooltip(el, () => i().worlds?.join(", ") ?? t("discover.haveVersion", { version: i().entry.version || "?" }))}>
            <Icon name="check" size={16} />
            <Show when={!props.tight}>{i().entry.enabled ? t("discover.have") : t("discover.haveOff")}</Show>
          </span>
        )}
      </Match>
      <Match when={away(h())}>
        <Button size="s" tone="ghost" iconEnd="external-link" class="disc-add" tip={t("discover.linkOnly", { site: sourceName(h().provider) })} onClick={() => void act(h(), props.ctx)}>
          {props.tight ? undefined : t("discover.website")}
        </Button>
      </Match>
    </Switch>
  );
}

function Save(props: { hit: SearchHit }) {
  const on = () => isFavorite(props.hit);
  return <Button size="s" tone="ghost" icon="bookmark" class="disc-save" data-on={on() ? "" : undefined} tip={on() ? t("discover.unsave") : t("discover.saveLater")} onClick={() => toggleFavorite(props.hit)} />;
}

function Pick(props: { hit: SearchHit; ctx: CardContext }) {
  return (
    <Show when={canBasket(props.hit) && !props.ctx.installed(props.hit)}>
      <span class="disc-check">
        <Checkbox checked={inBasket(props.hit)} label={t("discover.pickName", { name: props.hit.title })} onChange={() => toggleBasket(props.hit)} />
      </span>
    </Show>
  );
}

const Sources = (props: { hit: SearchHit }) => {
  const all = () => [props.hit, ...props.hit.alsoOn].map((x) => x.provider);
  const names = () => t("stores.in", { stores: all().map(sourceName).join(", ") });
  return (
    <span class="disc-twin" role="img" aria-label={names()} ref={(el) => tooltip(el, names)}>
      <For each={all()}>{(p) => <StoreMark store={p} size={14} />}</For>
    </span>
  );
};

export function Card(props: { hit: SearchHit; ctx: CardContext; view: "list" | "grid"; pictures?: boolean; active?: boolean; index?: Accessor<number> }) {
  const h = () => props.hit;
  const tags = createMemo(() => {
    const weight = h().kind === "shaderpack" ? shaderWeight(h().categories) : undefined;
    const loaders = !props.ctx.instance && h().kind === "mod" ? loaderNames(h().loaders).slice(0, 2) : [];
    return [...(weight ? [weight] : []), ...loaders, ...tagsOf(h()).slice(0, 3).map((c) => categoryName(c))].slice(0, 3);
  });
  const picture = () => (props.pictures ? remoteImage(h().bannerUrl, 480) : undefined);
  const stats = () => (
    <>
      <Show when={h().downloads}>
        <span ref={(el) => tooltip(el, () => t("discover.downloads", { count: h().downloads }))}>
          <Icon name="download" size={14} />
          <span class="num">{compact(h().downloads)}</span>
        </span>
      </Show>
      <span ref={(el) => tooltip(el, () => t("discover.updatedAt", { when: ago(h().updatedAt) }))}>
        <Icon name="clock" size={14} />
        <span class="truncate">{ago(h().updatedAt)}</span>
      </span>
    </>
  );
  return (
    <article
      class={props.view === "grid" ? "disc-tile" : "disc-row"}
      id={props.index ? `disc-hit-${props.index()}` : undefined}
      data-part="result"
      data-active={props.active ? "" : undefined}
      data-picked={inBasket(h()) ? "" : undefined}
      onContextMenu={(e) => openMenu(e, cardMenu(h(), props.ctx))}
    >
      <button type="button" class="open" aria-label={h().title} onClick={() => navigate(projectPath(h(), props.ctx.instance))} />
      <Show
        when={props.view === "grid"}
        fallback={
          <>
            <span class="disc-icon">
              <RemoteIcon url={h().iconUrl} name={h().title} size={48} />
              <Pick hit={h()} ctx={props.ctx} />
            </span>
            <span class="text">
              <span class="name">
                <b class="truncate">{h().title}</b>
                <Show when={h().author}>
                  <span class="by truncate">{t("discover.by", { name: h().author })}</span>
                </Show>
                <Sources hit={h()} />
              </span>
              <span class="about truncate">{h().description}</span>
            </span>
            <span class="tags">
              <For each={tags().slice(0, h().kind === "shaderpack" ? 1 : 2)}>{(x) => <span class="disc-tag">{x}</span>}</For>
            </span>
            <span class="stats">{stats()}</span>
            <span class="acts">
              <Save hit={h()} />
              <MainAction hit={h()} ctx={props.ctx} tight={props.ctx.tight} />
            </span>
          </>
        }
      >
        <Show when={props.pictures}>
          <span class="shot" style={{ "--tint": h().color ?? "var(--p-raise)" }}>
            <Show when={picture()} fallback={<RemoteIcon url={h().iconUrl} name={h().title} size={64} />}>
              {(p) => <img src={p()} alt="" loading="lazy" decoding="async" onError={(e) => (e.currentTarget.style.visibility = "hidden")} />}
            </Show>
            <Show when={tags()[0]}>{(x) => <span class="disc-tag">{x()}</span>}</Show>
          </span>
        </Show>
        <span class="head-line">
          <span class="disc-icon">
            <RemoteIcon url={h().iconUrl} name={h().title} size={44} />
            <Pick hit={h()} ctx={props.ctx} />
          </span>
          <span class="text">
            <span class="name">
              <b class="truncate">{h().title}</b>
              <Sources hit={h()} />
            </span>
            <Show when={h().author}>
              <span class="by truncate">{t("discover.by", { name: h().author })}</span>
            </Show>
          </span>
          <Save hit={h()} />
        </span>
        <span class="about clamp-2">{h().description}</span>
        <span class="foot">
          <span class="stats">{stats()}</span>
          <MainAction hit={h()} ctx={props.ctx} />
        </span>
      </Show>
    </article>
  );
}
