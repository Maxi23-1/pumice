import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import { pickFile } from "../../../lib/files";
import { bytes, t, tx } from "../../../lib/i18n";
import { useQuery, useRaw } from "../../../lib/query";
import { appSettings } from "../../../lib/state";
import { Button, Callout, ErrorNote, Icon, Segmented, Select, Setting, Skeleton, Slider, toastError } from "../../../ui/kit";
import { Group } from "../../settings/parts";
import type { JavaRequirement, JavaRuntime, PresetInfo } from "../api";
import { useInst } from "../data";
import { Follow, override } from "./Settings";

const mb = (n: number) => bytes(n * 1048576);

export default function Memory() {
  return (
    <>
      <MemoryGroup />
      <Java />
      <Presets />
    </>
  );
}

function MemoryGroup() {
  const d = useInst();
  const info = useQuery("app.info");
  const own = () => d.inst().overrides?.memory;
  const used = () => own() ?? appSettings()?.game?.memory;
  const fixed = () => {
    const m = used();
    return m?.mode === "fixed" ? m.max_mb : undefined;
  };
  const total = () => info()?.totalRamMb ?? 16384;
  // The same rule as the core: the system, the graphics driver and Java itself need their part.
  const safe = createMemo(() => Math.min(24576, Math.max(total() - Math.round(2048 + total() * 0.15) - 1024, Math.round(total() * 0.35))));
  const max = () => Math.floor(total() / 512) * 512;
  const [live, setLive] = createSignal<number>();
  const value = () => live() ?? fixed() ?? d.advice()?.heap?.maxMb ?? 4096;
  const zone = () => (value() > safe() ? "high" : value() < 1024 ? "low" : "ok");
  const save = (v: number) => {
    setLive();
    return override(d, { memory: { mode: "fixed", min_mb: Math.min(1024, v), max_mb: v } }).catch(toastError);
  };
  const reason = () => d.advice()?.reasons.filter((r) => r.key.startsWith("tuning.reason")) ?? [];
  return (
    <Group title={t("instance.memory")}>
      <Follow title={t("instance.memoryFor")} hint={t("instance.memoryHint")} own={!!own()} onReset={() => override(d, { memory: null })}>
        <Segmented
          label={t("instance.memory")}
          value={fixed() === undefined ? "auto" : "fixed"}
          onChange={(v) => void (v === "auto" ? override(d, { memory: { mode: "auto" } }) : save(Math.min(safe(), Math.round((d.advice()?.heap?.maxMb ?? 4096) / 256) * 256)))}
          options={[
            { value: "auto", label: t("common.auto") },
            { value: "fixed", label: t("instance.memoryOwn") },
          ]}
        />
      </Follow>
      <Show
        when={fixed() !== undefined}
        fallback={
          <div class="ins-advice">
            <Show when={!d.advice.error()} fallback={<ErrorNote error={d.advice.error()} retry={d.advice.refetch} />}>
              <Show when={d.advice()} fallback={<Skeleton h="44px" />}>
                {(a) => (
                  <>
                    <b class="ins-big num">{a().heap ? mb(a().heap!.maxMb) : t("common.default")}</b>
                    <p class="soft">{reason().map(tx).join(" ")}</p>
                  </>
                )}
              </Show>
            </Show>
          </div>
        }
      >
        <div class="ins-memory" data-zone={zone()}>
          <div class="row between">
            <b class="ins-big num">{mb(value())}</b>
            <span class="muted num">{t("instance.ofTotal", { size: mb(total()) })}</span>
          </div>
          <div class="ins-memory-track" style={{ "--safe": `${((safe() - 512) / (max() - 512)) * 100}%` }}>
            <Slider min={512} max={max()} step={256} value={fixed()!} label={t("instance.memory")} onInput={setLive} onCommit={(v) => void save(v)} />
          </div>
          <p class={zone() === "ok" ? "muted" : "ins-warn"}>
            {t(zone() === "ok" ? "instance.memoryOk" : zone() === "high" ? "instance.memoryHigh" : "instance.memoryLow", { size: mb(safe()) })}
          </p>
          <For each={zone() === "ok" ? (d.advice()?.warnings ?? []) : []}>{(w) => <p class="ins-warn">{tx(w)}</p>}</For>
        </div>
      </Show>
    </Group>
  );
}

function Java() {
  const d = useInst();
  const need = useRaw<JavaRequirement>("java.requirement", () => ({ instance: d.id, _: JSON.stringify([d.inst().java, d.inst().mcVersion]) }));
  const list = useRaw<JavaRuntime[]>("java.list", () => ({}));
  const path = () => {
    const j = d.inst().java;
    return j?.mode === "path" ? j.path : undefined;
  };
  const set = (p: string | undefined) => call("instances.update", { id: d.id, java: p ? { mode: "path", path: p } : { mode: "auto" } }).catch(toastError);
  const nameOf = (r: JavaRuntime) => `Java ${r.major}`;
  const options = createMemo(() => {
    const out = (list() ?? []).map((r) => ({ value: r.path, label: nameOf(r), hint: `${r.vendor} ${r.version}` }));
    if (path() && !out.some((o) => o.value === path())) out.push({ value: path()!, label: t("instance.javaOwnFile"), hint: path()!.split(/[\\/]/).slice(-3)[0] ?? "" });
    return [{ value: "", label: t("common.auto"), hint: t("instance.javaAutoHint") }, ...out, { value: "?", label: t("instance.javaChoose"), hint: "" }];
  });
  const choose = async (v: string) => {
    if (v !== "?") return set(v || undefined);
    const p = await pickFile({ title: t("instance.javaChoose") });
    if (!p) return;
    try {
      await call("java.probe" as never, { path: p } as never);
      await set(p);
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <Group title="Java">
      <Setting
        title={t("instance.javaVersion")}
        hint={
          <Show when={!need.error()} fallback={t("instance.javaUnknown")}>
            <Show when={need()} fallback={<Skeleton h="13px" w="260px" />}>
              {(n) => (
                <>
                  {tx(n().reason)} {n().runtime ? t(n().runtime!.managed ? "instance.javaManaged" : "instance.javaFound", { version: n().runtime!.version, vendor: n().runtime!.vendor }) : t("instance.javaWillGet", { major: n().major })}
                </>
              )}
            </Show>
          </Show>
        }
      >
        <Select value={path() ?? ""} options={options()} label={t("instance.javaVersion")} onChange={(v) => void choose(v)} style={{ width: "220px" }} />
      </Setting>
      <Show when={need()?.customRejected}>
        <div style={{ padding: "0 18px 16px" }}>
          <Callout tone="warn" actions={<Button size="s" onClick={() => set(undefined).then(() => undefined)}>{t("instance.useAuto")}</Button>}>
            {t("instance.javaRejected")}
          </Callout>
        </div>
      </Show>
    </Group>
  );
}

function Presets() {
  const d = useInst();
  const presets = useRaw<PresetInfo[]>("tuning.presets", () => ({ instance: d.id }));
  const own = () => d.inst().overrides?.jvmPreset;
  const current = () => own() ?? appSettings()?.game?.jvmPreset ?? "auto";
  const [flags, setFlags] = createSignal(false);
  const used = () => d.advice();
  return (
    <Group title={t("instance.preset")} hint={t("instance.presetHint")}>
      <Show when={!presets.error()} fallback={<ErrorNote error={presets.error()} retry={presets.refetch} />}>
        <Follow title={t("instance.presetNow")} own={!!own()} onReset={() => override(d, { jvmPreset: null })} hint={current() === "auto" && used() ? tx(used()!.reasons.find((r) => r.key.startsWith("tuning.choice"))) : undefined}>
          <Button size="s" tone="ghost" iconEnd={flags() ? "chevron-up" : "chevron-down"} aria-expanded={flags()} onClick={() => void setFlags(!flags())}>
            {t("instance.presetDetails")}
          </Button>
        </Follow>
        <Show when={flags() && used()}>
          <div class="ins-flags">
            <For each={used()!.flags} fallback={<span class="muted">{t("instance.noFlags")}</span>}>
              {(f) => (
                <div>
                  <code class="mono selectable">{f.arg}</code>
                  <span class="muted">{tx(f.why)}</span>
                </div>
              )}
            </For>
          </div>
        </Show>
        <div class="ins-presets" role="radiogroup" aria-label={t("instance.preset")}>
          <For each={presets()} fallback={<Skeleton h="120px" />}>
            {(p) => (
              <button type="button" role="radio" aria-checked={p.id === current()} onClick={() => void override(d, { jvmPreset: p.id })}>
                <b>
                  {tx(p.title)}
                  <Show when={current() === "auto" && p.id !== "auto" && used()?.preset === p.id}>
                    <span class="badge" data-tone="accent">
                      {t("instance.presetInUse")}
                    </span>
                  </Show>
                  <Show when={p.id === current()}>
                    <Icon name="check" size={16} />
                  </Show>
                </b>
                <span class="muted">{tx(p.description)}</span>
              </button>
            )}
          </For>
        </div>
      </Show>
    </Group>
  );
}
