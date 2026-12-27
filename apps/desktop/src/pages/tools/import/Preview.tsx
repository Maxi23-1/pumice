// What a file, a code or a link contains, before anything is installed.
import { createEffect, createSignal, For, on, Show } from "solid-js";
import { type ApiError, callRaw } from "../../../api/client";
import type { Instance, TaskInfo } from "../../../api/types";
import { copyText, openExternal } from "../../../lib/files";
import { bytes, t, tx } from "../../../lib/i18n";
import { useRaw } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { instances, waitTask } from "../../../lib/state";
import { LOADERS, loaderName } from "../../../shell/loaders";
import { Badge, Button, Callout, Checkbox, ErrorNote, Icon, Progress, Select, Skeleton, TextField, toast, toastError } from "../../../ui/kit";
import { isMissing, type ManualFile, type ManualResult, type PackInfo, type PackSource, raw } from "../api";
import { ToolHead } from "../parts";

export function Preview(props: { source: PackSource }) {
  const pack = useRaw<PackInfo>("packs.inspect", () => props.source);
  const [name, setName] = createSignal("");
  const [group, setGroup] = createSignal("");
  const [optional, setOptional] = createSignal<ReadonlySet<string>>(new Set());
  const [trusted, setTrusted] = createSignal(false);
  const [version, setVersion] = createSignal("");
  const [loader, setLoader] = createSignal("vanilla");
  const [manual, setManual] = createSignal<{ instance: string; files: ManualFile[] }>();
  const versions = useRaw<{ id: string; kind: string }[]>("versions.list", () => pack() && !pack()!.mcVersion && {});

  createEffect(
    on(pack, (p) => {
      if (!p) return;
      setName(p.name);
      setOptional(new Set(p.optional.map((f) => f.path)));
    }),
  );
  const groups = () => [...new Set(instances().map((i) => i.group).filter((g): g is string => !!g))].sort();
  const ready = () => !!pack() && !!name().trim() && (!!pack()!.mcVersion || !!version()) && (!pack()!.unknownHosts.length || trusted());

  const install = async () => {
    const p = pack()!;
    const info = (await callRaw("packs.install", {
      ...props.source,
      name: name().trim(),
      group: group() || undefined,
      optional: p.optional.length ? [...optional()] : undefined,
      allowHosts: p.unknownHosts,
      ...(p.mcVersion ? {} : { mcVersion: version(), ...(loader() === "vanilla" ? {} : { loader: { kind: loader() } }) }),
    })) as TaskInfo;
    // The instance page shows the progress; files to fetch by hand keep the player here.
    const end = waitTask(info).then((d) => {
      const i = d.result as Instance;
      toast({ tone: "ok", title: t("create.ready", { name: i.name }), action: { label: t("common.open"), run: () => navigate(`/instance/${encodeURIComponent(i.id)}`) } });
    });
    if (p.needsManual.length && info.subject) {
      setManual({ instance: info.subject, files: p.needsManual });
      end.catch(toastError);
    } else if (info.subject) {
      end.catch(toastError);
      navigate(`/instance/${encodeURIComponent(info.subject)}`);
    } else await end;
  };

  return (
    <Show when={!manual()} fallback={<Manual {...manual()!} />}>
      <ToolHead back="/tools/import" title={t("tools.import.previewTitle")} hint={t("tools.import.previewHint")} />
      <Show when={pack.error()}>
        {(e) => (
          <Show
            when={isMissing(e())}
            fallback={<ErrorNote error={e() as ApiError} retry={pack.refetch} />}
          >
            <Callout tone="warn" title={t("tools.missing")}>
              {t("tools.missingHint")}
            </Callout>
          </Show>
        )}
      </Show>
      <Show when={!pack() && !pack.error()}>
        <div role="status" class="card ti-running" data-pad>
          <h2>{t("tools.import.reading")}</h2>
          <Progress label={t("tools.import.reading")} />
          <Skeleton h="60px" r="12px" />
        </div>
      </Show>
      <Show when={pack()}>
        {(p) => (
          <div class="ti-pack">
            <section class="col">
              <div class="card" data-pad>
                <Badge>{t(`tools.import.format_${p().format}`)}</Badge>
                <h2 class="ti-name">
                  {p().name} <small class="muted">{p().version}</small>
                </h2>
                <Show when={p().summary}>
                  <p class="soft ti-summary">{p().summary}</p>
                </Show>
                <dl class="ti-facts">
                  <Show when={p().mcVersion}>
                    <Fact label="Minecraft" value={p().mcVersion!} />
                  </Show>
                  <Fact label={t("tools.import.loader")} value={`${loaderName(p().loader?.kind)} ${p().loader?.version ?? ""}`} />
                  <Fact label={t("tools.import.files")} value={String(p().fileCount)} />
                  <Show when={p().downloadSize}>
                    <Fact label={t("tools.import.download")} value={bytes(p().downloadSize)} />
                  </Show>
                </dl>
              </div>
              <Show when={p().incomplete}>
                {(e) => (
                  <Callout tone="warn" title={t("tools.import.incomplete")}>
                    {e().message} {e().hint}
                  </Callout>
                )}
              </Show>
              <For each={p().warnings}>{(w) => <Callout tone="warn">{tx(w)}</Callout>}</For>
              <Show when={p().optional.length}>
                <div>
                  <h3 class="ti-h">{t("tools.import.optional")}</h3>
                  <div class="list ti-scroll">
                    <For each={p().optional}>
                      {(f) => (
                        <div class="list-row">
                          <Checkbox
                            checked={optional().has(f.path)}
                            label={f.name}
                            onChange={(v) => {
                              const s = new Set(optional());
                              if (v) s.add(f.path);
                              else s.delete(f.path);
                              setOptional(s);
                            }}
                          />
                          <span class="grow truncate">{f.name}</span>
                          <span class="muted num">{f.size ? bytes(f.size) : ""}</span>
                        </div>
                      )}
                    </For>
                  </div>
                </div>
              </Show>
              <Show when={p().needsManual.length}>
                <Callout tone="info" title={t("tools.import.manual", { count: p().needsManual.length })}>
                  {t("tools.import.manualHint")}
                </Callout>
              </Show>
            </section>
            <aside class="card ti-side" data-pad>
              <label class="label">
                <span>{t("shell.name")}</span>
                <TextField value={name()} onInput={setName} />
              </label>
              <Show when={groups().length}>
                <div class="label">
                  <span>{t("tools.import.group")}</span>
                  <Select value={group()} label={t("tools.import.group")} onChange={setGroup} options={[{ value: "", label: t("common.none") }, ...groups().map((g) => ({ value: g, label: g }))]} />
                </div>
              </Show>
              <Show when={!p().mcVersion}>
                <div class="label">
                  <span>{t("tools.import.whichVersion")}</span>
                  <Select
                    value={version()}
                    label={t("tools.import.whichVersion")}
                    placeholder={t("tools.import.whichVersion")}
                    onChange={setVersion}
                    options={(versions() ?? []).filter((v) => v.kind === "release").map((v) => ({ value: v.id, label: v.id }))}
                  />
                </div>
                <div class="label">
                  <span>{t("tools.import.loader")}</span>
                  <Select value={loader()} label={t("tools.import.loader")} onChange={setLoader} options={[{ value: "vanilla", label: loaderName(undefined) }, ...LOADERS.map((l) => ({ value: l.id as string, label: l.name }))]} />
                </div>
              </Show>
              <Show when={p().unknownHosts.length}>
                <div class="ti-hosts">
                  <b>{t("tools.import.hosts")}</b>
                  <p class="hint">{t("tools.import.hostsHint")}</p>
                  <ul>
                    <For each={p().unknownHosts}>{(h) => <li>{h}</li>}</For>
                  </ul>
                  <div class="row gap-s">
                    <Checkbox checked={trusted()} onChange={setTrusted} label={t("tools.import.trust")} />
                    <span>{t("tools.import.trust")}</span>
                  </div>
                </div>
              </Show>
              <Button tone="primary" size="l" icon="download" disabled={!ready()} onClick={install}>
                {t("common.install")}
              </Button>
              <p class="hint">{t("tools.import.newInstance")}</p>
            </aside>
          </div>
        )}
      </Show>
    </Show>
  );
}

const Fact = (props: { label: string; value: string }) => (
  <div>
    <dt>{props.label}</dt>
    <dd>{props.value}</dd>
  </div>
);

/** Files whose authors only allow downloads from their own page. */
function Manual(props: { instance: string; files: ManualFile[] }) {
  const [files, setFiles] = createSignal(props.files);
  const look = async () => {
    const r = await raw<ManualResult>("packs.resolveManual", { instance: props.instance });
    setFiles(r.remaining);
    if (!r.remaining.length) {
      toast({ tone: "ok", title: t("tools.import.manualDone") });
      navigate(`/instance/${encodeURIComponent(props.instance)}`);
    } else toast({ tone: "info", title: t("tools.import.manualFound", { count: r.resolved.length }), body: t("tools.import.manualLeft", { count: r.remaining.length, folder: r.folder }) });
  };
  return (
    <>
      <ToolHead back={`/instance/${encodeURIComponent(props.instance)}`} title={t("tools.import.manual", { count: files().length })} hint={t("tools.import.manualSteps")} />
      <div class="list">
        <For each={files()}>
          {(f) => (
            <div class="list-row ti-row">
              <span class="ti-text">
                <b class="truncate">{f.name}</b>
                <span class="muted">{[f.reason === "gone" ? t("tools.import.gone") : t("tools.import.forbids"), f.size ? bytes(f.size) : ""].filter(Boolean).join(" · ")}</span>
              </span>
              <Show when={f.pageUrl} fallback={<Button size="s" icon="copy" onClick={() => copyText(f.name)}>{t("tools.import.copyName")}</Button>}>
                {(u) => (
                  <Button size="s" iconEnd="external-link" onClick={() => openExternal(u())}>
                    {t("tools.import.openPage")}
                  </Button>
                )}
              </Show>
            </div>
          )}
        </For>
      </div>
      <div class="ti-bar">
        <span class="grow muted">
          <Icon name="folder" /> {t("tools.import.manualWhere")}
        </span>
        <Button onClick={() => navigate(`/instance/${encodeURIComponent(props.instance)}`)}>{t("tools.import.later")}</Button>
        <Button tone="primary" onClick={look}>
          {t("tools.import.lookAgain")}
        </Button>
      </div>
    </>
  );
}
