// The instance as a file, with a say in every single thing that goes in.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import type { ExportGroupKind, ExportItem, LeftOut } from "../../../api/types";
import { saveFile } from "../../../lib/files";
import { bytes, num, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { runTask, taskFor } from "../../../lib/state";
import { Badge, Button, Callout, Checkbox, confirm, ErrorNote, Icon, type IconName, Progress, SearchField, Skeleton, TextField, toast } from "../../../ui/kit";
import { useInst } from "../data";
import { sourceName } from "../parts";
import type { ExportResult } from "./types";
import { LeftOutList } from "./What";

const FORMATS = [
  ["mrpack", "Modrinth"],
  ["curseforge", "CurseForge"],
  ["pumice", "Pumice"],
  ["multimc", "Prism / MultiMC"],
] as const;
type Format = (typeof FORMATS)[number][0];
const ICONS: Record<ExportGroupKind, IconName> = {
  mods: "blocks",
  resourcepacks: "palette",
  shaderpacks: "sun",
  datapacks: "braces",
  configs: "file-code",
  game_files: "sliders-horizontal",
  worlds: "globe",
  screenshots: "image",
  other: "folder",
};
const STEP = 150;
const nameOf = (i: ExportItem) => (i.path === "options.txt" ? t("share.file_options") : i.path === "servers.dat" ? t("share.file_servers") : i.name);

export function File() {
  const d = useInst();
  const [format, setFormat] = createSignal<Format>("mrpack");
  const [name, setName] = createSignal(d.inst().name);
  const [version, setVersion] = createSignal("1.0.0");
  const [summary, setSummary] = createSignal("");
  // Only what differs from the suggestion, so that another format keeps the choices.
  const [picks, setPicks] = createSignal<ReadonlyMap<string, boolean>>(new Map());
  const [allowed, setAllowed] = createSignal<ReadonlySet<string>>(new Set());
  const [open, setOpen] = createSignal<ReadonlySet<string>>(new Set());
  const [find, setFind] = createSignal("");
  const [result, setResult] = createSignal<ExportResult>();
  const list = useQuery("packs.exportPreview", () => ({ instance: d.id, format: format() }), { on: (e) => e.type === "contentChanged" && e.instance === d.id });
  createEffect(on([format, picks, allowed], () => setResult(), { defer: true }));

  const locked = (i: ExportItem) => !i.folder && i.risks.includes("credential");
  const chosen = (i: ExportItem) => !locked(i) && (picks().get(i.path) ?? i.selected);
  const pick = (items: ExportItem[], v: boolean) => setPicks((m) => new Map([...m, ...items.filter((i) => !locked(i)).map((i) => [i.path, v] as const)]));
  const stays = (i: ExportItem) => !i.mayEmbed && !allowed().has(i.path);
  const all = createMemo(() => list()?.groups.flatMap((g) => g.items) ?? []);
  const taken = createMemo(() => all().filter(chosen));
  const sums = createMemo(() => {
    const web = taken().filter((i) => i.reference);
    const inside = taken().filter((i) => !i.reference && !stays(i));
    return { web: web.length, inside: inside.length, size: inside.reduce((n, i) => n + i.size, 0) };
  });
  const risky = (...r: string[]) => taken().filter((i) => i.risks.some((x) => r.includes(x)));
  const unclear = createMemo(() => taken().filter(stays));
  const names = (items: ExportItem[]) => {
    const shown = items.slice(0, 4).map(nameOf).join(", ");
    return items.length > 4 ? `${shown}, ${t("share.andMore", { count: items.length - 4 })}` : shown;
  };
  const warnings = createMemo(() =>
    [
      { id: "secret", tone: "danger" as const, items: risky("secret", "credential") },
      { id: "servers", tone: "warn" as const, items: risky("server_address") },
      { id: "personal", tone: "warn" as const, items: risky("personal") },
      { id: "username", tone: "warn" as const, items: risky("user_name") },
      { id: "worlds", tone: "warn" as const, items: taken().filter((i) => i.path.startsWith("saves/")) },
    ].filter((w) => w.items.length),
  );
  const allow = async (items: ExportItem[]) => {
    const ok = await confirm({ title: t("share.allowTitle", { count: items.length }), body: t("share.allowBody", { names: names(items) }), confirm: t("share.allow"), icon: "check" });
    if (ok) setAllowed((s) => new Set([...s, ...items.map((i) => i.path)]));
  };
  const busy = () => taskFor(d.id, "packs.export");
  const save = async () => {
    const file = list()!.fileName;
    const extension = file.slice(file.lastIndexOf(".") + 1);
    const label = name().trim().replace(/[\\/:*?"<>|]/g, "") || file.slice(0, file.lastIndexOf("."));
    const path = await saveFile({ title: t("share.saveTitle"), name: `${label}${version().trim() ? ` ${version().trim()}` : ""}.${extension}`, extension });
    if (!path) return;
    const r = (await runTask("packs.export", {
      instance: d.id,
      format: format(),
      include: taken().map((i) => i.path),
      embed: [...allowed()],
      name: name().trim() || null,
      version: version().trim() || null,
      summary: summary().trim() || null,
      path,
    })) as ExportResult;
    setResult(r);
    toast({ tone: "ok", title: t("share.saved"), body: r.path.split(/[\\/]/).pop() });
  };
  const flipOpen = (k: string) =>
    setOpen((s) => {
      const next = new Set(s);
      if (!next.delete(k)) next.add(k);
      return next;
    });
  const matching = (items: ExportItem[]) => {
    const q = find().trim().toLowerCase();
    return q ? items.filter((i) => `${i.name} ${i.path}`.toLowerCase().includes(q)) : items;
  };
  const left = (): LeftOut[] => result()?.leftOut ?? [];

  return (
    <div class="sh-two">
      <div class="sh-main">
        <div class="ins-symptoms sh-formats" role="radiogroup" aria-label={t("share.format")}>
          <For each={FORMATS}>
            {([f, label]) => (
              <button type="button" role="radio" aria-checked={format() === f} onClick={() => setFormat(f)}>
                <b>{label}</b>
                <span class="muted">{t(`share.format_${f}`)}</span>
              </button>
            )}
          </For>
        </div>
        <Show when={list.error()}>{(e) => <ErrorNote error={e()} retry={list.refetch} />}</Show>
        <Show when={list()} fallback={<Show when={!list.error()}><Skeleton h="340px" r="16px" /></Show>}>
          <div class="card sh-tree" data-stale={list.loading() ? "" : undefined}>
            <header>
              <h3 class="grow">{t("share.goesIn")}</h3>
              <SearchField size="s" value={find()} onInput={setFind} placeholder={t("common.search")} aria-label={t("common.search")} />
            </header>
            <Show when={all().length} fallback={<p class="muted sh-none">{t("share.nothing")}</p>}>
              <For each={list()!.groups.map((g) => g.kind)}>
                {(kind) => {
                  const g = () => list()!.groups.find((x) => x.kind === kind);
                  const items = createMemo(() => matching(g()?.items ?? []));
                  const count = () => items().filter(chosen).length;
                  const wide = () => open().has(kind) || (!!find().trim() && items().length > 0);
                  const [limit, setLimit] = createSignal(STEP);
                  return (
                    <Show when={items().length}>
                      <div class="sh-group">
                        <div class="sh-head" onClick={() => flipOpen(kind)}>
                          <Checkbox label={t(`share.group_${kind}`)} checked={count() === 0 ? false : count() === items().length ? true : "mixed"} onChange={(v) => pick(items(), v)} />
                          <Icon name={ICONS[kind]} size={19} />
                          <button type="button" class="grow" aria-expanded={wide()} onClick={(e) => (e.stopPropagation(), flipOpen(kind))}>
                            <b>{t(`share.group_${kind}`)}</b>
                            <span class="muted">{t("share.ofMany", { n: num(count()), count: items().length })}</span>
                          </button>
                          <span class="muted">{bytes(g()?.size ?? 0)}</span>
                          <Icon name={wide() ? "chevron-up" : "chevron-down"} size={18} />
                        </div>
                        <Show when={wide()}>
                          <div class="sh-items">
                            <For each={items().slice(0, limit())}>
                              {(i) => (
                                <div class="sh-item" data-off={locked(i) ? "" : undefined} onClick={() => !locked(i) && pick([i], !chosen(i))}>
                                  <Show when={!locked(i)} fallback={<Icon name="lock" size={18} />}>
                                    <Checkbox label={i.name} checked={chosen(i)} onChange={(v) => pick([i], v)} />
                                  </Show>
                                  <span class="grow truncate">
                                    {kind === "configs" ? i.path.replace(/^config\//, "") : nameOf(i)}
                                    <Show when={!i.enabled}>
                                      <span class="muted"> {t("share.off")}</span>
                                    </Show>
                                  </span>
                                  <For each={i.risks}>{(r) => <Badge tone={r === "credential" || r === "secret" ? "danger" : "warn"}>{t(`share.risk_${r}`)}</Badge>}</For>
                                  <Show when={!i.mayEmbed}>
                                    <Show when={stays(i)} fallback={<Badge tone="ok">{t("share.withPermission")}</Badge>}>
                                      <Badge tone="warn" tip={i.licence ? t("share.licenceIs", { name: i.licence }) : t("share.licenceUnknown")}>
                                        {t("share.licence")}
                                      </Badge>
                                    </Show>
                                  </Show>
                                  <span class="muted sh-size">{i.reference ? t("share.from", { name: sourceName(i.reference) }) : bytes(i.size)}</span>
                                </div>
                              )}
                            </For>
                            <Show when={items().length > limit()}>
                              <button type="button" class="ins-link" onClick={() => setLimit(limit() + STEP)}>
                                {t("share.showMore", { count: items().length - limit() })}
                              </button>
                            </Show>
                          </div>
                        </Show>
                      </div>
                    </Show>
                  );
                }}
              </For>
              <Show when={find().trim() && !matching(all()).length}>
                <p class="muted sh-none">{t("common.noResults")}</p>
              </Show>
            </Show>
          </div>
        </Show>
      </div>
      <aside class="card sh-out">
        <h3>{t("share.yourFile")}</h3>
        <div class="sh-names">
          <label class="label">
            <span>{t("share.name")}</span>
            <TextField value={name()} onInput={setName} maxlength={80} />
          </label>
          <label class="label">
            <span>{t("share.version")}</span>
            <TextField value={version()} onInput={setVersion} maxlength={40} />
          </label>
        </div>
        <Show when={format() === "mrpack" || format() === "pumice"}>
          <label class="label">
            <span>{t("share.summary")}</span>
            <TextField value={summary()} onInput={setSummary} maxlength={200} placeholder={t("share.summaryHint")} />
          </label>
        </Show>
        <For each={warnings()}>
          {(w) => (
            <div class="sh-warn" data-tone={w.tone}>
              <Icon name={w.tone === "danger" ? "shield-alert" : "triangle-alert"} size={18} />
              <div>
                <b>{t(`share.warn_${w.id}`, { count: w.items.length })}</b>
                <span class="soft">{t(`share.warn_${w.id}Body`, { names: names(w.items) })}</span>{" "}
                <button type="button" class="ins-link" onClick={() => pick(w.items, false)}>
                  {t("share.leaveOut")}
                </button>
              </div>
            </div>
          )}
        </For>
        <Show when={(format() === "pumice" || format() === "multimc") && d.inst().notes?.trim()}>
          <div class="sh-warn" data-tone="warn">
            <Icon name="notebook-pen" size={18} />
            <div>
              <b>{t("share.warn_notes")}</b>
              <span class="soft">{t("share.warn_notesBody")}</span>
            </div>
          </div>
        </Show>
        <Show when={unclear().length}>
          <div class="sh-warn" data-tone="warn">
            <Icon name="lock" size={18} />
            <div>
              <b>{t("share.warn_licence", { count: unclear().length })}</b>
              <span class="soft">{t("share.warn_licenceBody", { names: names(unclear()) })}</span>{" "}
              <button type="button" class="ins-link" onClick={() => allow(unclear())}>
                {t("share.allow")}
              </button>
            </div>
          </div>
        </Show>
        <Show when={format() === "multimc"}>
          <p class="sh-note" data-tone="warn">
            <Icon name="info" size={17} /> {t("share.ownUse")}
          </p>
        </Show>
        <Show when={list()}>
          <dl class="ins-facts">
            <Show when={sums().web}>
              <div>
                <dt>{t("share.fromWeb")}</dt>
                <dd>{num(sums().web)}</dd>
              </div>
            </Show>
            <div>
              <dt>{t("share.inside")}</dt>
              <dd>{sums().inside ? t("share.insideSize", { count: sums().inside, size: bytes(sums().size) }) : t("common.none")}</dd>
            </div>
          </dl>
        </Show>
        <Show
          when={!busy()}
          fallback={
            <div role="status">
              <span class="soft">{t("share.saving")}</span>
              <Progress value={busy()!.progress} label={t("share.saving")} />
            </div>
          }
        >
          <Button tone="primary" size="l" icon="download" disabled={!list() || list.loading() || !(sums().web + sums().inside)} onClick={save}>
            {t("share.saveFile")}
          </Button>
        </Show>
        <Show when={result()}>
          {(r) => (
            <>
              <Callout tone="ok" title={t("share.savedAs", { name: r().path.split(/[\\/]/).pop()!, size: bytes(r().size) })}>
                {t(format() === "multimc" ? "share.savedOwn" : "share.savedBody")}
              </Callout>
              <LeftOutList items={left()} />
            </>
          )}
        </Show>
      </aside>
    </div>
  );
}
