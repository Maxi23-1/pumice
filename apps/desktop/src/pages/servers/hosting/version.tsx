// Choosing the kind of server and its version, for new servers and for existing ones.
import { createEffect, createMemo, createSignal, on, Show } from "solid-js";
import { call } from "../../../api/client";
import type { ServerView, ServerVersion, Software } from "../../../api/types";
import { t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { Button, Callout, Checkbox, confirm, Dialog, ErrorNote, Select, Skeleton, TextField, toast, toastError } from "../../../ui/kit";
import { openDialog } from "../../worlds/shared";
import { asError, done, isActive, needs, softwareName, takes } from "./shared";

export function SoftwareSelect(props: { value: Software | ""; onChange: (s: Software | "") => void; keep?: string }) {
  const all = useQuery("hosting.software");
  const info = createMemo(() => all()?.find((s) => s.id === props.value));
  return (
    <div class="col gap-s">
      <Select
        label={t("hosting.software")}
        value={props.value}
        onChange={props.onChange}
        options={[
          ...(props.keep ? [{ value: "" as const, label: props.keep }] : []),
          ...(all() ?? []).map((s) => ({ value: s.id, label: s.name, group: t(`hosting.group_${s.extends}`) })).sort((a, b) => a.group.localeCompare(b.group)),
        ]}
      />
      <Show when={info()}>
        {(i) => (
          <>
            <span class="hint">{tx(i().about)}</span>
            <Show when={i().note}>
              <Callout tone={i().id === "spigot" ? "warn" : "info"} icon={i().id === "spigot" ? "clock" : undefined}>
                {tx(i().note)}
              </Callout>
            </Show>
          </>
        )}
      </Show>
    </div>
  );
}

/** Versions a kind of server exists for. Picks the recommended one when nothing fits yet. */
export function VersionSelect(props: { software: Software; value: string | undefined; onChange: (v: string) => void; prefer?: string }) {
  const [all, setAll] = createSignal(false);
  const [list, setList] = createSignal<ServerVersion[]>();
  const [error, setError] = createSignal<unknown>();
  const load = async (software: Software) => {
    setList();
    setError();
    try {
      const v = await call("hosting.versions", { software });
      if (props.software !== software) return;
      setList(v);
      if (!v.some((x) => x.id === props.value)) {
        const pick = v.find((x) => x.id === props.prefer) ?? v.find((x) => x.recommended) ?? v.find((x) => !x.snapshot) ?? v[0];
        if (pick) props.onChange(pick.id);
      }
    } catch (e) {
      if (props.software === software) setError(e);
    }
  };
  createEffect(on(createMemo(() => props.software), (s) => void load(s)));
  const chosen = () => list()?.find((v) => v.id === props.value);
  const best = () => list()?.find((v) => v.recommended);
  // Newer than the newest finished build: the makers call what they have a test version.
  const early = () => !!best() && !!chosen() && list()!.indexOf(chosen()!) < list()!.indexOf(best()!);
  return (
    <Show when={!error()} fallback={<ErrorNote error={error()} retry={() => load(props.software)} />}>
      <Show when={list()} fallback={<Skeleton h="var(--p-control)" r="var(--p-radius-m)" />}>
        <div class="col gap-s">
          <div class="row">
            <Select
              style={{ flex: 1 }}
              searchable
              label={t("hosting.version")}
              value={props.value}
              onChange={props.onChange}
              options={list()!
                .filter((v) => all() || !v.snapshot || v.id === props.value)
                .map((v) => ({ value: v.id, label: v.id, hint: v.recommended ? t("hosting.recommended") : v.snapshot ? t("hosting.testVersion") : "" }))}
            />
            <Show when={list()!.some((v) => v.snapshot)}>
              <button type="button" class="row gap-s" tabindex={-1} onClick={() => setAll(!all())}>
                <Checkbox checked={all()} onChange={setAll} label={t("hosting.showTest")} />
                <span>{t("hosting.showTest")}</span>
              </button>
            </Show>
          </div>
          <Show when={early()}>
            <span class="hint hst-warn">{t("hosting.earlyVersion", { software: softwareName(props.software), version: best()!.id })}</span>
          </Show>
        </div>
      </Show>
    </Show>
  );
}

export const changeVersion = (s: ServerView, to?: Software) => openDialog((close) => <ChangeVersion server={s} to={to} close={close} />);

function ChangeVersion(props: { server: ServerView; to?: Software; close: () => void }) {
  const s = props.server;
  const [software, setSoftware] = createSignal<Software>(props.to ?? s.software);
  const [version, setVersion] = createSignal<string | undefined>(s.mcVersion);
  const [build, setBuild] = createSignal("");
  const [expert, setExpert] = createSignal(false);
  const same = () => software() === s.software && version() === s.mcVersion && !build().trim();
  const loses = () => takes(s.software) !== "nothing" && takes(s.software) !== takes(software()) && !!s.content?.length;
  const go = async () => {
    const params = { server: s.id, software: software(), mcVersion: version(), ...(build().trim() ? { build: build().trim() } : {}) };
    let info;
    try {
      info = await call("hosting.changeVersion", params);
    } catch (e) {
      if (needs(e) !== "allowOlder") throw e;
      const yes = await confirm({ title: t("hosting.olderTitle", { version: version()! }), body: t("hosting.olderBody", { version: s.mcVersion }), confirm: t("hosting.olderConfirm"), tone: "danger", icon: "triangle-alert" });
      if (!yes) return;
      info = await call("hosting.changeVersion", { ...params, allowOlder: true });
    }
    props.close();
    done(info).then(
      () => toast({ tone: "ok", title: t("hosting.versionChanged", { name: s.name, version: `${softwareName(software())} ${version()}` }) }),
      (e) => toastError(asError(e)),
    );
  };
  return (
    <Dialog
      open
      title={t("hosting.changeTitle")}
      onClose={props.close}
      footer={
        <>
          <Button onClick={props.close}>{t("common.cancel")}</Button>
          <Button tone="primary" icon={same() ? "wrench" : "download"} disabled={!version() || isActive(s)} onClick={go}>
            {t(same() ? "hosting.repair" : "hosting.change")}
          </Button>
        </>
      }
    >
      <div class="col gap-l">
        <Show when={isActive(s)}>
          <Callout tone="warn">{t("hosting.stopFirst")}</Callout>
        </Show>
        <div class="label">
          <span>{t("hosting.software")}</span>
          <SoftwareSelect value={software()} onChange={(v) => v && setSoftware(v)} />
        </div>
        <div class="label">
          <span>{t("hosting.version")}</span>
          <VersionSelect software={software()} value={version()} onChange={setVersion} />
        </div>
        <Show when={loses()}>
          <Callout tone="warn">{t(takes(s.software) === "mods" ? "hosting.losesMods" : "hosting.losesPlugins")}</Callout>
        </Show>
        <Callout tone="info" icon="archive">
          {t(same() ? "hosting.repairNote" : "hosting.changeNote")}
        </Callout>
        <Show
          when={expert()}
          fallback={
            <Button size="s" tone="ghost" icon="chevron-down" style={{ "align-self": "flex-start" }} onClick={() => void setExpert(true)}>
              {t("hosting.moreOptions")}
            </Button>
          }
        >
          <label class="label">
            <span>{t("hosting.build")}</span>
            <TextField value={build()} onInput={setBuild} placeholder={t("hosting.buildNewest")} />
            <span class="hint">{t("hosting.buildHint")}</span>
          </label>
        </Show>
      </div>
    </Dialog>
  );
}
