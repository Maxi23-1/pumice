import { createMemo, createSignal, For, Show } from "solid-js";
import { bytes, t, tx } from "../../lib/i18n";
import { useQuery, useRaw } from "../../lib/query";
import { appSettings, setSettings } from "../../lib/state";
import { Button, Select, Setting, Slider, Switch, TextField } from "../../ui/kit";
import { Group } from "./parts";

interface Preset {
  id: string;
  title: { key: string; en: string };
  description: { key: string; en: string };
  flags: { arg: string; why: { key: string; en: string } }[];
}

const SIZES = [
  [1280, 720],
  [1600, 900],
  [1920, 1080],
  [2560, 1440],
] as const;

/** Defaults for every instance. Each instance can override them on its own page. */
export default function GameSettings() {
  const g = () => appSettings()!.game!;
  const set = (game: object) => void setSettings({ game });
  const info = useQuery("app.info");
  const presets = useRaw<Preset[]>("tuning.presets");
  const [flags, setFlags] = createSignal(false);
  const [expert, setExpert] = createSignal(false);

  const fixed = () => (g().memory?.mode === "fixed" ? (g().memory as { max_mb: number }).max_mb : undefined);
  // The number follows the finger; the setting is written when it is let go.
  const [dragged, setDragged] = createSignal<number>();
  const shown = () => dragged() ?? fixed() ?? 4096;
  const total = () => info()?.totalRamMb ?? 8192;
  // Past this point the system starts to swap and the game stutters.
  const safe = () => Math.max(2048, Math.floor((total() * 0.6) / 512) * 512);
  const preset = createMemo(() => presets()?.find((p) => p.id === (g().jvmPreset ?? "auto")));
  const size = () => `${g().width}x${g().height}`;
  const sizes = createMemo(() => {
    const list: { value: string; label: string }[] = SIZES.map(([w, h]) => ({ value: `${w}x${h}`, label: `${w} × ${h}` }));
    if (!list.some((s) => s.value === size())) list.push({ value: size(), label: `${g().width} × ${g().height}` });
    return list;
  });

  return (
    <>
      <Group title={t("settings.gameMemory")} hint={t("settings.gameDefaults")}>
        <Setting title={t("settings.memoryAuto")} hint={t("settings.memoryAutoHint")}>
          <Switch
            label={t("settings.memoryAuto")}
            checked={fixed() === undefined}
            onChange={(on) => set({ memory: on ? { mode: "auto", min_mb: null, max_mb: null } : { mode: "fixed", min_mb: 1024, max_mb: Math.min(4096, safe()) } })}
          />
        </Setting>
        <Show when={fixed() !== undefined}>
          <Setting title={t("settings.memoryAmount")} hint={shown() > safe() ? <span style={{ color: "var(--p-warn-text)" }}>{t("settings.memoryTooMuch", { size: bytes(total() * 1024 * 1024) })}</span> : t("settings.memoryAmountHint")} stack>
            <div class="row">
              <Slider label={t("settings.memoryAmount")} value={shown()} min={1024} max={Math.max(2048, total() - 1024)} step={256} onInput={setDragged} onCommit={(max_mb) => set({ memory: { mode: "fixed", min_mb: Math.min(1024, max_mb), max_mb } })} />
              <b class="num" style={{ width: "72px", "text-align": "end" }}>
                {bytes(shown() * 1024 * 1024)}
              </b>
            </div>
          </Setting>
        </Show>
        <Setting title={t("settings.preset")} hint={tx(preset()?.description) || t("settings.presetHint")}>
          <Select
            label={t("settings.preset")}
            value={g().jvmPreset ?? "auto"}
            options={(presets() ?? []).map((p) => ({ value: p.id, label: tx(p.title) }))}
            onChange={(jvmPreset) => set({ jvmPreset })}
            style={{ width: "210px" }}
          />
        </Setting>
        <Show when={preset()?.flags?.length}>
          <div class="setting" data-stack>
            <Button size="s" tone="ghost" icon={flags() ? "chevron-up" : "chevron-down"} onClick={() => void setFlags(!flags())} style={{ "align-self": "flex-start" }}>
              {t("settings.presetFlags", { count: preset()!.flags.length })}
            </Button>
            <Show when={flags()}>
              <ul class="flags selectable">
                <For each={preset()!.flags}>
                  {(f) => (
                    <li>
                      <code>{f.arg}</code>
                      <span>{tx(f.why)}</span>
                    </li>
                  )}
                </For>
              </ul>
            </Show>
          </div>
        </Show>
      </Group>

      <Group title={t("settings.gameWindow")}>
        <Setting title={t("settings.fullscreen")}>
          <Switch label={t("settings.fullscreen")} checked={!!g().fullscreen} onChange={(fullscreen) => set({ fullscreen })} />
        </Setting>
        <Setting title={t("settings.windowSize")} hint={t("settings.windowSizeHint")}>
          <Select
            label={t("settings.windowSize")}
            value={size()}
            options={sizes()}
            onChange={(v) => {
              const [width, height] = v.split("x").map(Number);
              set({ width, height });
            }}
            style={{ width: "170px" }}
          />
        </Setting>
      </Group>

      <Group title={t("settings.gameSafety")}>
        <Setting title={t("settings.snapshots")} hint={t("settings.snapshotsHint")}>
          <Switch label={t("settings.snapshots")} checked={g().autoSnapshots !== false} onChange={(autoSnapshots) => set({ autoSnapshots })} />
        </Setting>
        <Setting title={t("settings.record")} hint={t("settings.recordHint")}>
          <Switch label={t("settings.record")} checked={!!g().recordPerformance} onChange={(recordPerformance) => set({ recordPerformance })} />
        </Setting>
        <Setting title={t("settings.priority")} hint={t("settings.priorityHint")}>
          <Switch label={t("settings.priority")} checked={!!g().highPriority} onChange={(highPriority) => set({ highPriority })} />
        </Setting>
      </Group>

      <Group
        title={t("settings.expert")}
        hint={t("settings.expertHint")}
        bare={!expert()}
        end={
          <Button size="s" icon={expert() ? "chevron-up" : "chevron-down"} onClick={() => void setExpert(!expert())}>
            {expert() ? t("common.hide") : t("common.show")}
          </Button>
        }
      >
        <Show when={expert()}>
          <For
            each={
              [
                ["jvmArgs", "-Dexample=true"],
                ["gameArgs", "--demo"],
                ["preLaunch", ""],
                ["wrapper", "gamemoderun"],
                ["postExit", ""],
              ] as const
            }
          >
            {([key, example]) => {
              const list = key === "jvmArgs" || key === "gameArgs";
              const value = () => (list ? ((g()[key] as string[] | undefined) ?? []).join(" ") : ((g()[key] as string | undefined) ?? ""));
              return (
                <Setting title={t(`settings.x_${key}`)} hint={t(`settings.x_${key}Hint`)} stack>
                  <TextField
                    class="mono"
                    value={value()}
                    placeholder={example}
                    aria-label={t(`settings.x_${key}`)}
                    onCommit={(v) => set({ [key]: list ? splitArgs(v.trim()) : v.trim() })}
                  />
                </Setting>
              );
            }}
          </For>
        </Show>
      </Group>
    </>
  );
}

/** Split like a shell: spaces separate, double quotes keep together. */
export function splitArgs(s: string): string[] {
  return (s.match(/(?:[^\s"]+|"[^"]*")+/g) ?? []).map((x) => x.replaceAll('"', ""));
}
