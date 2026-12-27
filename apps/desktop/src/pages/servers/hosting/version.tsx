// Choosing the kind of server and its version, for new servers and for existing ones.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { call } from "../../../api/client";
import type { CheckedPort, ServerBuild, ServerView, ServerVersion, Software } from "../../../api/types";
import { date, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { Badge, Button, Callout, Checkbox, confirm, Dialog, Empty, ErrorNote, Icon, SearchField, Select, Skeleton, TextField, toast, toastError } from "../../../ui/kit";
import { LoaderIcon } from "../../../ui/loader-icon";
import { openDialog } from "../../worlds/shared";
import { asError, done, isActive, needs, softwareIcon, softwareName, takes } from "./shared";

const GROUPS = ["plugins", "mods", "both", "nothing"] as const;

/** The kind of server: what is chosen, and on demand the whole list with a line about each. */
export function SoftwareSelect(props: { value: Software; onChange: (s: Software) => void; note?: string }) {
  const all = useQuery("hosting.software");
  const [open, setOpen] = createSignal(false);
  const [text, setText] = createSignal("");
  const info = createMemo(() => all()?.find((s) => s.id === props.value));
  const shown = createMemo(() => {
    const words = text().trim().toLowerCase();
    return (all() ?? []).filter((s) => `${s.name} ${tx(s.about)}`.toLowerCase().includes(words));
  });
  const pick = (s: Software) => {
    props.onChange(s);
    setOpen(false);
    setText("");
  };
  return (
    <div class="col gap-s" data-part="hosting-software">
      <button type="button" class="hst-kind" aria-expanded={open()} onClick={() => setOpen(!open())}>
        <LoaderIcon name={softwareIcon(props.value)} size={26} />
        <span class="grow">
          <b>{softwareName(props.value)}</b>
          <span>{props.note ?? tx(info()?.about)}</span>
        </span>
        <Icon name={open() ? "chevron-up" : "chevron-down"} />
      </button>
      <Show when={open()}>
        <div class="hst-kinds" ref={(el) => setTimeout(() => el.querySelector("input")?.focus())}>
          <SearchField value={text()} onInput={setText} placeholder={t("hosting.softwareSearch")} />
          <div class="hst-kinds-list" role="radiogroup" aria-label={t("hosting.software")}>
            <For each={GROUPS}>
              {(g) => (
                <Show when={shown().some((s) => s.extends === g)}>
                  <h4>{t(`hosting.group_${g}`)}</h4>
                  <p class="hint">{t(`hosting.group_${g}Hint`)}</p>
                  <For each={shown().filter((s) => s.extends === g)}>
                    {(s) => (
                      <button type="button" class="hst-kind" role="radio" aria-checked={s.id === props.value} onClick={() => pick(s.id)}>
                        <LoaderIcon name={softwareIcon(s.id)} size={24} />
                        <span class="grow">
                          <b>
                            {s.name}
                            <Show when={s.recommended}> <Badge tone="accent">{t("hosting.recommendedKind")}</Badge></Show>
                          </b>
                          <span>{tx(s.about)}</span>
                        </span>
                        <Show when={s.id === props.value}>
                          <Icon name="check" />
                        </Show>
                      </button>
                    )}
                  </For>
                </Show>
              )}
            </For>
            <Show when={all() && !shown().length}>
              <Empty icon="search" title={t("common.noResults")} />
            </Show>
          </div>
        </div>
      </Show>
      <Show when={!open() && info()?.note}>
        <Callout tone={takes(props.value) === "both" || props.value === "spigot" ? "warn" : "info"} icon={props.value === "spigot" ? "clock" : undefined}>
          {tx(info()!.note)}
        </Callout>
      </Show>
    </div>
  );
}

/** Builds for one version, the newest finished one first in mind. `undefined` means that one. */
export function BuildSelect(props: { software: Software; version: string | undefined; value: string | undefined; onChange: (build: string | undefined) => void; current?: string | null }) {
  const [list, setList] = createSignal<ServerBuild[]>();
  const [error, setError] = createSignal<unknown>();
  const [typed, setTyped] = createSignal(false);
  const key = createMemo(() => `${props.software}\n${props.version ?? ""}`);
  const load = async () => {
    const [software, mcVersion] = [props.software, props.version];
    const asked = key();
    setList();
    setError();
    if (!mcVersion) return;
    try {
      const l = await call("hosting.builds", { software, mcVersion });
      if (asked === key()) setList(l);
    } catch (e) {
      if (asked === key()) setError(e);
    }
  };
  createEffect(on(key, (_, before) => {
    if (before !== undefined) props.onChange(undefined);
    void load();
  }));
  const best = () => list()?.find((b) => b.recommended) ?? list()?.[0];
  const about = (b: ServerBuild) =>
    [
      b.id === best()?.id ? t("hosting.buildBest") : "",
      b.id === props.current ? t("hosting.buildNow") : "",
      b.channel === "stable" ? "" : t(`hosting.channel_${b.channel}`),
      b.loader ?? "",
      b.releasedAt ? date(b.releasedAt) : "",
    ]
      .filter(Boolean)
      .join(" · ");
  return (
    <Show when={!error()} fallback={<ErrorNote error={error()} retry={load} />}>
      <Show when={list()} fallback={<Skeleton h="var(--p-control)" r="var(--p-radius-m)" />}>
        <Show when={list()!.length} fallback={<p class="hst-only hint">{t("hosting.buildOnly")}</p>}>
          <Show
            when={!typed()}
            fallback={<TextField value={props.value ?? ""} onInput={(v) => props.onChange(v.trim() || undefined)} placeholder={t("hosting.buildHint")} aria-label={t("hosting.build")} autofocus />}
          >
            <Select
              searchable
              label={t("hosting.build")}
              value={props.value ?? best()!.id}
              onChange={(v) => (v === OTHER ? void setTyped(true) : props.onChange(v === best()!.id ? undefined : v))}
              options={[...list()!.map((b) => ({ value: b.id, label: b.id, hint: about(b) })), { value: OTHER, label: t("hosting.other") }]}
            />
          </Show>
        </Show>
      </Show>
    </Show>
  );
}
const OTHER = "\0other";

/** A free port to pick, or one to type, which is looked at right away. */
export function PortSelect(props: { value: number | undefined; onChange: (port: number | undefined) => void; server?: string; onBad?: (bad: boolean) => void }) {
  const ports = useQuery("hosting.ports", () => ({ server: props.server }));
  const [typed, setTyped] = createSignal(false);
  const [text, setText] = createSignal("");
  const [answer, setAnswer] = createSignal<CheckedPort>();
  const number = () => (/^\d{1,5}$/.test(text().trim()) && +text() > 0 && +text() < 65536 ? +text() : undefined);
  const look = async (v: string) => {
    setText(v);
    setAnswer();
    const port = number();
    props.onBad?.(!!v.trim() && !port);
    if (!port) return;
    // An existing server is only changed when the port works.
    if (!props.server) props.onChange(port);
    const r = await call("hosting.ports", { server: props.server, check: port }).catch(() => undefined);
    if (number() !== port || !r?.checked) return;
    setAnswer(r.checked);
    props.onBad?.(!r.checked.free);
    if (props.server && r.checked.free) props.onChange(port);
  };
  const problem = () => (text().trim() && !number() ? t("hosting.portRange") : answer() && !answer()!.free ? (answer()!.by ? t("hosting.portTakenBy", { name: answer()!.by! }) : t("hosting.portTaken")) : undefined);
  const options = () => {
    const p = ports();
    if (!p) return [];
    const own = props.server ? props.value : undefined;
    const rest = [p.automatic, ...p.free].filter((x) => x !== own);
    return [
      ...(own ? [{ value: String(own), label: String(own), hint: t("hosting.portNow") }] : [{ value: "", label: t("hosting.portAutomatic", { port: String(p.automatic) }) }]),
      ...(own ? rest : rest.slice(1)).map((x) => ({ value: String(x), label: String(x), hint: x === 25565 ? t("hosting.portUsual") : t("hosting.portFree") })),
      { value: OTHER, label: t("hosting.other") },
    ];
  };
  return (
    <Show when={ports() ?? ports.error()} fallback={<Skeleton h="var(--p-control)" r="var(--p-radius-m)" />}>
      <Show
        when={!typed() && ports()}
        fallback={
          <div class="col gap-s">
            <TextField value={text()} {...(props.server ? { onCommit: look } : { onInput: look })} inputmode="numeric" placeholder="25565" aria-label={t("hosting.port")} invalid={!!problem()} autofocus />
            <Show when={problem()} fallback={<Show when={answer()?.free}><span class="hint">{t("hosting.portGood")}</span></Show>}>
              <span class="hint hst-bad">{problem()}</span>
            </Show>
          </div>
        }
      >
        <Select label={t("hosting.port")} value={props.value ? String(props.value) : ""} onChange={(v) => (v === OTHER ? void setTyped(true) : props.onChange(v ? +v : undefined))} options={options()} />
      </Show>
    </Show>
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
  const [build, setBuild] = createSignal<string>();
  const newest = () => software() === s.software && version() === s.mcVersion && !build();
  const losesMods = () => ["mods", "both"].includes(takes(s.software)) && !["mods", "both"].includes(takes(software()));
  const losesPlugins = () => ["plugins", "both"].includes(takes(s.software)) && !["plugins", "both"].includes(takes(software()));
  const go = async () => {
    const params = { server: s.id, software: software(), mcVersion: version(), ...(build() ? { build: build() } : {}) };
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
          <Button tone="primary" icon={newest() ? "wrench" : "download"} disabled={!version() || isActive(s)} onClick={go}>
            {t(newest() ? "hosting.updateRepair" : "hosting.change")}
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
          <SoftwareSelect value={software()} onChange={setSoftware} />
        </div>
        <div class="label">
          <span>{t("hosting.version")}</span>
          <VersionSelect software={software()} value={version()} onChange={setVersion} />
        </div>
        <div class="label">
          <span>{t("hosting.build")}</span>
          <BuildSelect software={software()} version={version()} value={build()} onChange={setBuild} current={software() === s.software && version() === s.mcVersion ? s.build : undefined} />
        </div>
        <Show when={s.content?.length && (losesMods() || losesPlugins())}>
          <Callout tone="warn">{t(losesMods() ? "hosting.losesMods" : "hosting.losesPlugins")}</Callout>
        </Show>
        <Callout tone="info" icon="archive">
          {t(newest() ? "hosting.repairNote" : "hosting.changeNote")}
        </Callout>
      </div>
    </Dialog>
  );
}
