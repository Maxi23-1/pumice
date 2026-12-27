// All versions of one installed project, to go forward or back on purpose.
import { createMemo, createSignal, Show } from "solid-js";
import type { ContentEntry, Version } from "../../../api/types";
import { compact, date, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { Badge, Button, Dialog, ErrorNote, Icon, SearchField, Skeleton, Switch, VirtualList } from "../../../ui/kit";
import { type InstData, useInst } from "../data";
import * as ops from "../ops";
import { shortVersion } from "../parts";
import { Changelog } from "./Changelog";
import { openVersions, versionsOf } from "./versions-state";

export function VersionsHost() {
  const d = useInst();
  const entry = () => (versionsOf() ? d.item(versionsOf()!)?.entry : undefined);
  return <Show when={entry()?.origin && entry()}>{(e) => <VersionsDialog d={d} entry={e()} onClose={() => openVersions()} />}</Show>;
}

function VersionsDialog(props: { d: InstData; entry: ContentEntry; onClose: () => void }) {
  // The entry changes under the dialog once another version is in place; it stays what it was.
  const e = props.entry;
  const o = e.origin!;
  const mc = props.d.inst().mcVersion;
  const list = useQuery("content.versions", () => ({ provider: o.provider, projectId: o.projectId, instance: props.d.id, kind: e.kind }));
  const [all, setAll] = createSignal(false);
  const [text, setText] = createSignal("");
  const [open, setOpen] = createSignal<Version>();
  const fits = createMemo(() => new Set(list()?.compatible));
  const shown = createMemo(() => {
    const f = text().trim().toLowerCase();
    return (list()?.versions ?? []).filter((v) => (all() || fits().has(v.id) || v.id === o.versionId) && (!f || `${v.number} ${v.name} ${v.gameVersions.join(" ")}`.toLowerCase().includes(f)));
  });
  const use = async (v: Version) => {
    props.onClose();
    await ops.switchVersion(props.d, e, v.id);
  };
  return (
    <Dialog open width={680} title={t("instance.versionsOf", { name: e.name })} onClose={props.onClose}>
      <Show when={!list.error()} fallback={<ErrorNote error={list.error()} retry={list.refetch} />}>
        <Show
          when={!open()}
          fallback={
            <div class="col">
              <div class="row gap-s">
                <Button size="s" tone="ghost" icon="arrow-left" onClick={() => void setOpen()}>
                  {t("common.back")}
                </Button>
                <b class="grow truncate num">{open()!.number}</b>
                <Show when={open()!.id !== o.versionId}>
                  <Button size="s" tone="primary" onClick={() => use(open()!)}>
                    {t("instance.useThis")}
                  </Button>
                </Show>
              </div>
              <Changelog version={open()!} />
            </div>
          }
        >
          <div class="row" style={{ "margin-bottom": "12px" }}>
            <SearchField size="s" value={text()} onInput={setText} placeholder={t("instance.searchVersions")} fieldClass="grow" />
            <label class="row gap-s">
              <span class="soft">{t("instance.otherGames")}</span>
              <Switch checked={all()} onChange={setAll} label={t("instance.otherGames")} />
            </label>
          </div>
          <div class="ins-versions">
            <Show when={list()} fallback={<Skeleton h="260px" r="12px" />}>
              <Show when={shown().length} fallback={<p class="muted">{t(all() ? "common.noResults" : "instance.noFitting", { mc })}</p>}>
                <VirtualList items={shown()} rowHeight={58}>
                  {(v) => (
                    <div class="ins-version" data-on={v.id === o.versionId ? "" : undefined}>
                      <div class="grow">
                        <div class="row gap-s">
                          <b class="truncate num" title={v.number}>
                            {shortVersion(v.number, mc)}
                          </b>
                          <Show when={v.channel !== "release"}>
                            <Badge tone="warn">{t(`instance.channel_${v.channel}`)}</Badge>
                          </Show>
                          <Show when={v.id === list()!.recommended}>
                            <Badge tone="ok">{t("instance.bestFit")}</Badge>
                          </Show>
                          <Show when={!fits().has(v.id)}>
                            <Badge tone="danger">{gameRange(v.gameVersions)}</Badge>
                          </Show>
                        </div>
                        <span class="muted num">
                          {date(v.publishedAt)} · {t("instance.downloads", { n: compact(v.downloads) })}
                        </span>
                      </div>
                      <Button size="s" tone="ghost" icon="file-text" tip={t("instance.changes")} onClick={() => void setOpen(v)} />
                      <Show
                        when={v.id !== o.versionId}
                        fallback={
                          <span class="row gap-s ins-now">
                            <Icon name="check" size={16} />
                            {t("common.installed")}
                          </span>
                        }
                      >
                        <Button size="s" tone="soft" onClick={() => use(v)}>
                          {t("instance.useThis")}
                        </Button>
                      </Show>
                    </div>
                  )}
                </VirtualList>
              </Show>
            </Show>
          </div>
        </Show>
      </Show>
    </Dialog>
  );
}

const gameRange = (l: string[]) => (l.length > 1 ? `${l[0]} … ${l[l.length - 1]}` : (l[0] ?? "?"));
