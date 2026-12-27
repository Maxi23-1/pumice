import { createEffect, createMemo, createSignal, For, lazy, Match, on, onCleanup, Show, Suspense, Switch as Flow } from "solid-js";
import { assetUrl, call } from "../../api/client";
import type { CatalogueSkin, Cape, WardrobeSkin } from "../../api/types";
import { openExternal, saveAs, saveFile, useFileDrop } from "../../lib/files";
import { t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate, query, setQuery } from "../../lib/router";
import { instanceById } from "../../lib/state";
import { toTrash } from "../../lib/trash";
import { useCommands } from "../../shell/CommandPalette";
import { Head } from "../../ui/art";
import {
  Badge,
  Button,
  confirm,
  Empty,
  ErrorNote,
  Icon,
  MenuButton,
  type MenuEntry,
  openMenu,
  Popover,
  prompt,
  SearchField,
  Segmented,
  Skeleton,
  Switch,
  Tabs,
  toast,
  toastError,
  useWidth,
  VirtualList,
} from "../../ui/kit";
import { TagsDialog } from "../gallery/TagsDialog";
import { Find } from "./Find";
import { foundName, foundPath, paintOver, siteOf } from "./catalogue";
import { AddDialog, addFiles, GameLayersDialog, reasonOf, WearDialog } from "./dialogs";
import { ALL_PARTS, bitOf, layersOf, OUTER, run } from "./parts";
import { loadImage } from "./pixels";
import { Player, plainWings, SkinThumb } from "./Player";
import type { BackItem, Pose, Viewer } from "./viewer";
import "./wardrobe.css";

const Editor = lazy(() => import("./Editor"));

export default function Wardrobe() {
  return (
    <Show when={query().get("edit")} keyed fallback={<DressingRoom />}>
      {(id) => (
        <Suspense>
          <Editor id={id} />
        </Suspense>
      )}
    </Show>
  );
}

export const touchUp = (sha1: string) => navigate(`/wardrobe?edit=${sha1}`);

// The skin somebody tries on from the catalogue, and the ones they kept: catalogue id to wardrobe id.
// Outside of the page, so that a look at the editor does not lose them.
const [found, setFound] = createSignal<CatalogueSkin>();
const [kept, setKept] = createSignal<ReadonlyMap<string, string>>(new Map());

function DressingRoom() {
  const finding = () => query().get("tab") === "find";
  if (!finding()) setFound();
  const skins = useQuery("skins.list", () => ({}), { on: (e) => e.type === "accountsChanged" || (e.type === "custom" && e.topic === "skinsChanged") });
  const accounts = useQuery("accounts.list", () => ({}), { on: ["accountsChanged", "settingsChanged"] });
  const account = createMemo(() => accounts()?.find((a) => a.active));
  const current = useQuery("skins.current", () => account() && { account: account()!.id }, { on: ["accountsChanged"] });

  // A signal and not the address: changing the address scrolls the page back to the top.
  const [picked, setPicked] = createSignal(query().get("skin") ?? undefined);
  const [cape, setCape] = createSignal<string | null>();
  const [back, setBack] = createSignal<BackItem>("cape");
  const [parts, setParts] = createSignal(ALL_PARTS);
  const [pose, setPose] = createSignal<Pose>("idle");
  const [adding, setAdding] = createSignal(false);
  const [wearing, setWearing] = createSignal(false);
  const [gameLayers, setGameLayers] = createSignal(false);
  const [tagging, setTagging] = createSignal<WardrobeSkin>();
  const [viewer, setViewer] = createSignal<Viewer>();

  const known = createMemo(() => [...new Set((skins() ?? []).flatMap((s) => s.tags ?? []))].sort((a, b) => a.localeCompare(b)));
  const worn = () => skins()?.find((s) => s.sha1 === current()?.skin);
  const own = () => skins()?.find((s) => s.sha1 === picked()) ?? worn();
  const trying = createMemo(() => (found() ? undefined : own()));
  const offline = () => account()?.kind === "offline";
  const locked = () => account() && !offline() && ["expired", "needsAttention"].includes(account()!.status);
  const capes = () => current()?.capes ?? [];
  const tryingCape = () => (cape() === undefined ? (current()?.cape ?? null) : cape());
  const newSkin = () => !!found() || (!!trying() && (trying()!.sha1 !== current()?.skin || trying()!.variant !== current()?.variant));
  const newCape = () => !offline() && tryingCape() !== (current()?.cape ?? null);

  createEffect(on([picked, found], () => setParts(ALL_PARTS), { defer: true }));
  // Somebody else's clothes are not a choice of this account.
  createEffect(on(() => account()?.id, () => setCape(undefined), { defer: true }));

  const [capeImage, setCapeImage] = createSignal<TexImageSource>();
  createEffect(() => {
    const c = capes().find((x) => x.id === tryingCape());
    if (!c) return void setCapeImage();
    let gone = false;
    onCleanup(() => (gone = true));
    loadImage(`/skin/cape/${c.texture}.png`).then((i) => gone || setCapeImage(i), () => gone || setCapeImage());
  });
  const wings = createMemo(() => (back() === "elytra" ? (capeImage() ?? plainWings()) : undefined));

  const select = (s: WardrobeSkin) => {
    // The list of the core may take a moment to have a new one.
    if (skins() && !skins()!.some((x) => x.sha1 === s.sha1)) skins.set([s, ...skins()!]);
    setFound();
    setPicked(s.sha1);
  };
  const keep = async (f: CatalogueSkin) => {
    const s = await call("skins.add", { catalogue: f.id, name: foundName(f), variant: f.variant });
    setKept(new Map(kept()).set(f.id, s.sha1));
    select(s);
    return s;
  };
  const keepAndSay = async (f: CatalogueSkin) => {
    const s = await keep(f);
    toast({ tone: "ok", title: t("wardrobe.added", { name: s.name }) });
  };
  const isKept = (f: CatalogueSkin) => !!skins()?.some((s) => s.sha1 === kept().get(f.id));
  const paintFound = (f: CatalogueSkin) => {
    setFound(f);
    paintOver(`catalogue/${f.id}`, foundName(f), f.variant);
  };
  const dropping = useFileDrop((paths) => void addFiles(paths.filter((p) => /\.png$/i.test(p))).then((s) => s && select(s)));

  const wear = async () => {
    const a = account();
    if (!a) return;
    const f = found();
    const s = f ? await keep(f) : trying();
    if (!s) return;
    if (offline()) return void setWearing(true);
    if (f || newSkin()) await run("skins.apply", { account: a.id, skin: s.sha1 });
    if (newCape()) await run("skins.setCape", { account: a.id, cape: tryingCape() ?? null });
    setCape(undefined);
    toast({ tone: "ok", title: t("wardrobe.wornOnline", { name: s.name }) });
  };
  const reset = async () => {
    const yes = await confirm({ title: t("wardrobe.resetTitle"), body: offline() ? t("wardrobe.resetOffline") : t("wardrobe.resetOnline"), confirm: t("wardrobe.reset"), icon: "rotate-ccw" });
    if (!yes) return;
    await run("skins.reset", { account: account()!.id });
    setPicked(undefined);
    toast({ tone: "ok", title: t("wardrobe.resetDone") });
  };

  const menu = (s: WardrobeSkin): MenuEntry[] => [
    { label: t("wardrobe.touchUp"), icon: "brush", onSelect: () => touchUp(s.sha1) },
    { label: s.favourite ? t("wardrobe.unfavourite") : t("wardrobe.favourite"), icon: "heart", onSelect: () => call("skins.update", { skin: s.sha1, favourite: !s.favourite }) },
    { label: t("common.rename"), icon: "pencil", onSelect: () => renameSkin(s) },
    { label: t("wardrobe.editTags"), icon: "tag", onSelect: () => void setTagging(s) },
    { label: t("wardrobe.exportPng"), icon: "file-down", onSelect: () => exportSkin(s) },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", disabled: !!s.wornBy?.length, onSelect: () => removeSkin(s) },
  ];

  const foundMenu = (f: CatalogueSkin): MenuEntry[] => [
    !!account() && !locked() && { label: t("wardrobe.wear"), icon: "shirt", onSelect: () => (setFound(f), wear()) },
    { label: isKept(f) ? t("wardrobe.saved") : t("wardrobe.saveFound"), icon: isKept(f) ? "check" : "plus", disabled: isKept(f), onSelect: () => keepAndSay(f) },
    { label: t("wardrobe.touchUp"), icon: "brush", onSelect: () => paintFound(f) },
    !!f.page && { separator: true },
    !!f.page && { label: t("wardrobe.openPage", { site: siteOf(f) }), icon: "external-link", onSelect: () => openExternal(f.page!) },
  ];
  const builtInMenu = (): MenuEntry[] => (account() ? [{ label: t("wardrobe.touchUp"), icon: "brush", onSelect: paintBuiltIn }] : []);
  const paintBuiltIn = () => paintOver(`account/${account()!.id}`, account()!.name, current()?.variant);
  const thisMenu = () => (found() ? foundMenu(found()!) : trying() ? menu(trying()!) : builtInMenu());
  const photo = async () => {
    const blob = await viewer()?.photo();
    if (blob) await saveAs(new Uint8Array(await blob.arrayBuffer()), `${name()}.png`, "image/png");
  };
  const look = { front: () => viewer()?.turnTo(0.45, 0.1, 1), behind: () => viewer()?.turnTo(Math.PI + 0.45, 0.1, 1), closeUp: () => viewer()?.turnTo(0.3, 0.06, 2.3) };
  const stageMenu = (): MenuEntry[] => [
    ...thisMenu(),
    ...(viewer()
      ? ([
          { separator: true },
          { label: t("wardrobe.front"), icon: "user-round", onSelect: look.front },
          { label: t("wardrobe.behind"), icon: "rotate-3d", onSelect: look.behind },
          { label: t("wardrobe.closeUp"), icon: "zoom-in", onSelect: look.closeUp },
          { label: t("wardrobe.photo"), icon: "camera", onSelect: photo },
        ] as MenuEntry[])
      : []),
  ];

  useCommands(() => [
    { id: "wd:find", title: t("wardrobe.tab_find"), words: "skin catalogue search download", group: t("shell.actions"), icon: "search", run: () => setQuery({ tab: "find" }) },
    { id: "wd:add", title: t("wardrobe.add"), words: "skin png player", group: t("shell.actions"), icon: "plus", run: () => setAdding(true) },
    { id: "wd:blank", title: t("wardrobe.fromScratch"), words: "skin editor draw paint", group: t("shell.actions"), icon: "brush", run: () => touchUp("new") },
    { id: "wd:layers", title: t("wardrobe.gameLayers"), words: "hat jacket sleeves cape", group: t("shell.actions"), icon: "layers", run: () => setGameLayers(true) },
  ]);

  const name = () => (found() ? foundName(found()!) : undefined) ?? trying()?.name ?? account()?.name ?? t("wardrobe.nobody");
  const path = () => (found() ? foundPath(found()!) : trying() ? `/skin/${trying()!.sha1}.png` : account() ? `/skin/account/${account()!.id}.png` : undefined);
  const flat = () => (found() ? `/skin-body/catalogue/${found()!.id}.png?s=512` : trying() ? `/skin-body/${trying()!.sha1}.png?s=512` : `/skin-body/account/${account()?.id}.png?s=512`);

  return (
    <div class="page wd" data-over={dropping() ? "" : undefined}>
      <section class="wd-stage" data-part="wardrobe-stage" aria-label={t("wardrobe.stage")}>
        <div class="wd-view" onContextMenu={(e) => path() && openMenu(e, stageMenu())}>
          <Show when={path()} fallback={<Show when={accounts() && skins()} fallback={<Skeleton h="100%" r="0" />}><Empty icon="shirt" title={t("wardrobe.nobody")} /></Show>}>
            {(p) => (
              <Player
                skin={p()}
                flat={flat()}
                variant={found()?.variant ?? trying()?.variant ?? current()?.variant ?? "classic"}
                back={back() === "cape" && !capeImage() ? "none" : back()}
                backImage={back() === "elytra" ? wings() : capeImage()}
                parts={parts()}
                pose={pose()}
                label={name()}
                onReady={setViewer}
              />
            )}
          </Show>
          <div class="wd-turn btn-group">
            <Button size="s" tone="ghost" icon="user-round" tip={t("wardrobe.front")} onClick={look.front} />
            <Button size="s" tone="ghost" icon="rotate-3d" tip={t("wardrobe.behind")} onClick={look.behind} />
            <Button size="s" tone="ghost" icon="zoom-in" tip={t("wardrobe.closeUp")} onClick={look.closeUp} />
          </div>
          <Show when={(trying() || found()) && account()}>
            {(a) => (
              <div class="wd-who">
                <Head account={a().id} size={22} />
                <span class="truncate">{a().name}</span>
              </div>
            )}
          </Show>
          <div class="wd-pose">
            <Segmented
              label={t("wardrobe.pose")}
              value={pose()}
              onChange={setPose}
              options={(["still", "idle", "walk", "wave"] as const).map((v) => ({ value: v, label: t(`wardrobe.pose_${v}`) }))}
            />
          </div>
        </div>

        <div class="wd-card-foot">
          <div class="row between gap-s">
            <h2 class="grow truncate">{name()}</h2>
            <Show when={trying()}>
              {(s) => (
                <>
                  <Button icon="brush" tip={t("wardrobe.touchUp")} onClick={() => touchUp(s().sha1)} />
                  <MenuButton
                    icon="ellipsis-vertical"
                    tip={t("common.more")}
                    items={() => [
                      ...menu(s()),
                      { separator: true },
                      { label: t("wardrobe.gameLayers"), icon: "layers", onSelect: () => setGameLayers(true) },
                      { label: t("wardrobe.reset"), icon: "rotate-ccw", disabled: !current()?.skin, onSelect: reset },
                    ]}
                  />
                </>
              )}
            </Show>
            <Show when={found()}>
              {(f) => (
                <>
                  <Button icon={isKept(f()) ? "check" : "plus"} tip={t(isKept(f()) ? "wardrobe.saved" : "wardrobe.saveFound")} disabled={isKept(f())} onClick={() => keepAndSay(f())} />
                  <Button icon="brush" tip={t("wardrobe.touchUp")} onClick={() => paintFound(f())} />
                  <MenuButton icon="ellipsis-vertical" tip={t("common.more")} items={() => foundMenu(f())} />
                </>
              )}
            </Show>
            <Show when={!found() && !trying() && account()}>
              <Button icon="brush" tip={t("wardrobe.touchUp")} onClick={paintBuiltIn} />
            </Show>
          </div>
          <Status />
          <Flow>
            <Match when={accounts() && !account()}>
              <p class="hint">{t("wardrobe.noAccount")}</p>
              <Button tone="primary" size="l" icon="user-plus" onClick={() => navigate("/settings/accounts")}>
                {t("shell.addAccount")}
              </Button>
            </Match>
            <Match when={locked()}>
              <p class="hint">{reasonOf(account()!)}</p>
              <Button size="l" icon="log-in" onClick={() => navigate("/settings/accounts")}>
                {t("wardrobe.fixAccount")}
              </Button>
            </Match>
            <Match when={newSkin() || newCape()}>
              <Button tone="primary" size="l" icon="shirt" onClick={wear}>
                {newSkin() && newCape() ? t("wardrobe.wearLook") : newCape() ? t("wardrobe.wearCape") : t("wardrobe.wear")}
              </Button>
            </Match>
            <Match when={offline() && worn()}>
              <Button size="l" icon="layout-grid" onClick={() => setWearing(true)}>
                {t("wardrobe.changeWhere")}
              </Button>
            </Match>
          </Flow>
        </div>
      </section>

      <div class="wd-side">
        <header class="page-head">
          <div class="grow">
            <h1>{t("wardrobe.title")}</h1>
          </div>
          <Button tone="soft" icon="plus" onClick={() => setAdding(true)}>
            {t("wardrobe.add")}
          </Button>
        </header>
        <Tabs
          label={t("wardrobe.title")}
          value={finding() ? "find" : "yours"}
          onChange={(v) => {
            if (v !== "find") setFound();
            setQuery({ tab: v === "find" ? v : null, q: null, c: null, sort: null, site: null });
          }}
          tabs={[
            { value: "yours", label: t("wardrobe.yours"), icon: "shirt" },
            { value: "find", label: t("wardrobe.tab_find"), icon: "search" },
          ]}
        />
        <Show when={!finding()} fallback={<Find tried={found()?.id ?? [...kept()].find(([, sha1]) => sha1 === picked())?.[0]} saved={isKept} onTry={setFound} onEdit={paintFound} menu={foundMenu} />}>
        <Fitting />
        <Show when={capes().length}>
          <Capes capes={capes()} value={tryingCape() ?? null} onChange={(c) => (setCape(c), c && setBack("cape"), c && viewer()?.turnTo(Math.PI + 0.5))} />
        </Show>
        <Library />
        </Show>
      </div>

      <Show when={adding()}>
        <AddDialog onClose={() => setAdding(false)} onAdded={select} onBlank={() => touchUp("new")} />
      </Show>
      <Show when={wearing() && trying() && account()}>
        <WearDialog skin={trying()!} account={account()!} current={current()} onClose={() => setWearing(false)} />
      </Show>
      <Show when={tagging()} keyed>
        {(s) => (
          <TagsDialog
            title={t("wardrobe.editTags")}
            tags={[s.tags ?? []]}
            known={known()}
            onClose={() => setTagging()}
            onSave={(c) => call("skins.update", { skin: s.sha1, tags: [...(s.tags ?? []).filter((x) => !c.remove.includes(x)), ...c.add] })}
          />
        )}
      </Show>
      <Show when={gameLayers()}>
        <GameLayersDialog onClose={() => setGameLayers(false)} />
      </Show>
    </div>
  );

  function Status() {
    const where = () => (current()?.instances ?? []).filter((i) => instanceById(i)).length;
    return (
      <div class="wd-status">
        <Flow fallback={<span class="muted">{t("wardrobe.tryingOn")}</span>}>
          <Match when={found()}>
            {(f) => (
              <span class="muted truncate">
                {f().site === "player" ? t("wardrobe.playerSkin") : f().author ? t("wardrobe.byOn", { author: f().author!, site: siteOf(f()) }) : siteOf(f())}
              </span>
            )}
          </Match>
          <Match when={!account()}>
            <span class="muted">{trying() ? t("wardrobe.tryingOn") : ""}</span>
          </Match>
          <Match when={!newSkin() && !newCape() && worn()}>
            <Badge tone="ok" icon="check">
              {offline() ? t("wardrobe.wearingIn", { count: where() }) : t("wardrobe.wearingEveryone")}
            </Badge>
          </Match>
          <Match when={!trying()}>
            <span class="muted">{t("wardrobe.builtIn")}</span>
          </Match>
        </Flow>
      </div>
    );
  }

  /** Arms, outer layer and what hangs on the back, in one row. */
  function Fitting() {
    const [open, setOpen] = createSignal(false);
    const [el, setEl] = createSignal<HTMLButtonElement>();
    const used = (p: (typeof OUTER)[number]["id"]) => trying()?.layers?.[p] !== false;
    const off = () => OUTER.filter((o) => used(o.id) && !(parts() & bitOf(o.id)));
    const keep = async () => {
      const s = trying()!;
      const made = await call("skins.layers", { skin: s.sha1, layers: layersOf(parts()), name: t("wardrobe.without", { name: s.name, parts: off().map((o) => t(`wardrobe.part_${o.id}`).toLowerCase()).join(", ") }) });
      setOpen(false);
      select(made);
      toast({ tone: "ok", title: t("wardrobe.added", { name: made.name }) });
    };
    return (
      <div class="card wd-fit" data-part="wardrobe-fitting">
        <Show when={trying()}>
          {(s) => (
            <div class="wd-field">
              <span>{t("wardrobe.arms")}</span>
              <Segmented
                label={t("wardrobe.arms")}
                value={s().variant}
                onChange={(v) => void call("skins.update", { skin: s().sha1, variant: v }).catch(toastError)}
                options={[
                  { value: "classic", label: t("wardrobe.classic") },
                  { value: "slim", label: t("wardrobe.slim") },
                ]}
              />
            </div>
          )}
        </Show>
        <div class="wd-field">
          <span>{t("wardrobe.back")}</span>
          <Segmented
            label={t("wardrobe.back")}
            value={back() === "cape" && !capeImage() ? "none" : back()}
            onChange={(v) => {
              setBack(v);
              if (v !== "none") viewer()?.turnTo(Math.PI + 0.5);
            }}
            options={[
              { value: "none", label: t("common.none") },
              ...(capeImage() ? [{ value: "cape" as const, label: t("wardrobe.cape") }] : []),
              { value: "elytra", label: t("wardrobe.wings") },
            ]}
          />
        </div>
        <Show when={trying()}>
          <div class="wd-field">
            <span>{t("wardrobe.outer")}</span>
            <Button ref={setEl} icon="layers" iconEnd="chevron-down" aria-expanded={open()} onClick={() => void setOpen(!open())}>
              {off().length ? t("wardrobe.partsHidden", { count: off().length }) : t("wardrobe.partsAll")}
            </Button>
          </div>
        </Show>
        <Popover open={open()} onClose={() => setOpen(false)} anchor={el()} align="end" style={{ width: "290px" }}>
          <For each={OUTER}>
            {(o) => (
              <label class="menu-item wd-switch" aria-disabled={!used(o.id)}>
                <span class="grow">{t(`wardrobe.part_${o.id}`)}</span>
                <Show when={used(o.id)} fallback={<span class="muted">{t("wardrobe.empty")}</span>}>
                  <Switch label={t(`wardrobe.part_${o.id}`)} checked={!!(parts() & bitOf(o.id))} onChange={() => setParts(parts() ^ bitOf(o.id))} />
                </Show>
              </label>
            )}
          </For>
          <div class="menu-sep" />
          <div class="wd-pop-foot">
            <Button size="s" tone="soft" icon="copy-check" disabled={!off().length} onClick={keep}>
              {t("wardrobe.keepWithout")}
            </Button>
            <Button size="s" tone="ghost" icon="gamepad-2" onClick={() => (setOpen(false), setGameLayers(true))}>
              {t("wardrobe.hideInGame")}
            </Button>
          </div>
        </Popover>
      </div>
    );
  }

  function Library() {
    const [ref, width] = useWidth();
    const [filter, setFilter] = createSignal("");
    const [only, setOnly] = createSignal<string>();
    const shown = createMemo(() => {
      const f = filter().trim().toLowerCase();
      const o = only();
      return (skins() ?? []).filter((s) => (!f || `${s.name} ${(s.tags ?? []).join(" ")}`.toLowerCase().includes(f)) && (!o || (o === "*" ? s.favourite : s.tags?.includes(o))));
    });
    const columns = () => Math.max(2, Math.floor((width() + 12) / 160));
    const chip = (id: string, label: string, icon?: "heart") => (
      <button type="button" class="chip" aria-pressed={only() === id} onClick={() => setOnly(only() === id ? undefined : id)}>
        <Show when={icon}>{(i) => <Icon name={i()} />}</Show>
        {label}
      </button>
    );
    return (
      <section class="section wd-lib" ref={ref}>
        <header>
          <span class="grow" />
          <Show when={(skins()?.length ?? 0) > 5}>
            <SearchField size="s" value={filter()} onInput={setFilter} placeholder={t("wardrobe.filter")} fieldStyle={{ width: "190px" }} />
          </Show>
        </header>
        <Show when={known().length || skins()?.some((s) => s.favourite)}>
          <div class="row wrap gap-s wd-tags">
            {chip("*", t("wardrobe.favourites"), "heart")}
            <For each={known()}>{(x) => chip(x, x)}</For>
          </div>
        </Show>
        <Flow>
          <Match when={skins.error()}>
            <ErrorNote error={skins.error()} retry={skins.refetch} />
          </Match>
          <Match when={!skins()}>
            <div class="wd-grid" style={{ "--n": columns() }}>
              <For each={Array.from({ length: columns() * 2 })}>{() => <Skeleton h="212px" r="var(--p-radius-l)" />}</For>
            </div>
          </Match>
          <Match when={!skins()!.length}>
            <div class="card">
              <Empty
                icon="shirt"
                title={t("wardrobe.emptyTitle")}
                actions={
                  <>
                    <Button tone="soft" icon="search" onClick={() => setQuery({ tab: "find" })}>
                      {t("wardrobe.tab_find")}
                    </Button>
                    <Button icon="plus" onClick={() => setAdding(true)}>
                      {t("wardrobe.add")}
                    </Button>
                    <Button icon="brush" onClick={() => touchUp("new")}>
                      {t("wardrobe.fromScratch")}
                    </Button>
                  </>
                }
              >
                {t("wardrobe.emptyBody")}
              </Empty>
            </div>
          </Match>
          <Match when={!shown().length}>
            <Empty icon="search" title={t("common.noResults")} />
          </Match>
          <Match when={width()}>
            <VirtualList items={shown()} columns={columns()} rowHeight={212} gap={12}>
              {(s) => <Card skin={s} width={(width() - 12 * (columns() - 1)) / columns()} />}
            </VirtualList>
          </Match>
        </Flow>
      </section>
    );
  }

  function Card(props: { skin: WardrobeSkin; width: number }) {
    const s = () => props.skin;
    const on = () => trying()?.sha1 === s().sha1;
    return (
      <div class="wd-skin" data-part="skin-card" data-on={on() ? "" : undefined} onContextMenu={(e) => openMenu(e, menu(s()))}>
        <button type="button" class="open" aria-label={s().name} aria-pressed={on()} onClick={() => select(s())} onDblClick={() => touchUp(s().sha1)} />
        <SkinThumb path={`/skin/${s().sha1}.png`} flat={`/skin-body/${s().sha1}.png?s=128`} variant={s().variant} width={Math.floor(props.width)} height={166} />
        <div class="wd-name">
          <Show when={s().wornBy?.length}>
            <Icon name="circle-check" size={16} class="wd-worn" />
            <span class="sr-only">{t("wardrobe.on")}</span>
          </Show>
          <b class="truncate">{s().name}</b>
          <Show when={s().favourite}>
            <Icon name="heart" size={14} class="wd-heart" />
          </Show>
        </div>
        <span class="wd-more">
          <MenuButton size="s" tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(s())} />
        </span>
      </div>
    );
  }
}

function Capes(props: { capes: Cape[]; value: string | null; onChange: (id: string | null) => void }) {
  return (
    <section class="section">
      <header>
        <h2>{t("wardrobe.capes")}</h2>
      </header>
      <div class="wd-capes" role="radiogroup" aria-label={t("wardrobe.capes")}>
        <button type="button" role="radio" class="wd-cape" aria-checked={props.value === null} onClick={() => props.onChange(null)}>
          <span class="wd-cloth">
            <Icon name="ban" size={22} />
          </span>
          {t("common.none")}
        </button>
        <For each={props.capes}>
          {(c) => (
            <button type="button" role="radio" class="wd-cape" aria-checked={props.value === c.id} onClick={() => props.onChange(c.id)}>
              <span class="wd-cloth">
                {/* Same kind of request as the viewer makes, so that the cached answer serves both. */}
                <img crossorigin="anonymous" src={assetUrl(`/skin/cape/${c.texture}.png`)} alt="" />
              </span>
              <span class="truncate">{c.name}</span>
            </button>
          )}
        </For>
      </div>
    </section>
  );
}

// ---- things done to one skin ---------------------------------------------------------------------

async function renameSkin(s: WardrobeSkin) {
  const name = await prompt({ title: t("wardrobe.renameTitle"), label: t("shell.name"), value: s.name, confirm: t("common.rename") });
  if (name) await call("skins.update", { skin: s.sha1, name });
}

async function exportSkin(s: WardrobeSkin) {
  const path = await saveFile({ title: t("wardrobe.exportPng"), name: `${s.name}.png`, extension: "png" });
  if (!path) return;
  await call("skins.export", { skin: s.sha1, path, overwrite: true });
  toast({ tone: "ok", title: t("wardrobe.exported", { name: s.name }) });
}

async function removeSkin(s: WardrobeSkin) {
  if (await confirm({ title: t("wardrobe.deleteTitle", { name: s.name }), body: t("wardrobe.deleteBody"), confirm: t("shell.moveToTrash"), tone: "danger", icon: "trash-2" })) await toTrash("skins.delete", { skin: s.sha1 });
}
