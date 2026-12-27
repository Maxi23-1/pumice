import { createEffect, createMemo, createSignal, For, onCleanup, Show } from "solid-js";
import { createStore, unwrap } from "solid-js/store";
import { callRaw } from "../../api/client";
import { t } from "../../lib/i18n";
import { chooseTheme, loadThemes, refreshLook, setUi, themes } from "../../lib/state";
import { applyLook, seedOf } from "../../theme/apply";
import { isHex } from "../../theme/color";
import { buildPalette, COLOR_TOKENS, type Mode } from "../../theme/palette";
import type { Theme } from "../../theme/themes";
import { Button, Callout, Segmented, Setting, Slider, Switch, TextField, toast } from "../../ui/kit";
import { Group } from "./parts";

interface Report {
  ok: boolean;
  errors: { path?: string; message: string }[];
  warnings: { path?: string; message: string }[];
  cssRemoved?: { what?: string; reason?: string; text?: string }[];
}

/** Edits a copy; the whole launcher previews it live, and leaving without saving restores the old look. */
export default function ThemeEditor(props: { theme: Theme; onClose: () => void }) {
  const [draft, setDraft] = createStore<Theme>(structuredClone(unwrap(props.theme)));
  const [mode, setMode] = createSignal<Mode>(draft.modes.includes("dark") ? "dark" : "light");
  const [report, setReport] = createSignal<Report>();
  const seed = createMemo(() => seedOf({ theme: draft, mode: mode(), accent: null }));
  const derived = createMemo(() => buildPalette(seed(), mode()) as Record<string, string>);
  const radius = () => parseInt(draft.tokens?.all?.["--p-radius-l"] ?? "18", 10);

  createEffect(() => {
    // Touch every nested value so that any edit repaints.
    const snapshot = JSON.parse(JSON.stringify(draft)) as Theme;
    applyLook({ theme: { ...snapshot, css: undefined }, mode: mode(), accent: null });
  });
  onCleanup(refreshLook);

  const token = (name: string) => draft.tokens?.[mode()]?.[name];
  const setToken = (group: "all" | Mode, name: string, value: string | undefined) => {
    const tokens = structuredClone(unwrap(draft.tokens) ?? {});
    const g = { ...tokens[group] };
    if (value === undefined) delete g[name];
    else g[name] = value;
    setDraft("tokens", { ...tokens, [group]: g });
  };
  const setRadius = (v: number) => {
    const tokens = structuredClone(unwrap(draft.tokens) ?? {});
    setDraft("tokens", { ...tokens, all: { ...tokens.all, "--p-radius-l": `${v}px`, "--p-radius-m": `${Math.round(v * 0.67)}px`, "--p-radius-s": `${Math.round(v * 0.44)}px` } });
  };

  const save = async () => {
    const theme = JSON.parse(JSON.stringify(draft));
    delete theme.builtin;
    delete theme.plugin;
    theme.seed = { ...seed() };
    const r = (await callRaw("themes.validate", { theme })) as Report;
    setReport(r);
    if (!r.ok) return;
    await callRaw("themes.save", { theme });
    await loadThemes();
    // The theme carries its own accent; the launcher-wide one would cover it.
    await setUi({ accent: null });
    await chooseTheme(theme.id);
    toast({ tone: "ok", title: t("settings.themeSaved", { name: theme.name }) });
    props.onClose();
  };

  return (
    <div class="editor">
      <div class="row">
        <Button tone="ghost" icon="arrow-left" tip={t("common.back")} onClick={props.onClose} />
        <TextField fieldClass="grow" value={draft.name} onInput={(v) => setDraft("name", v)} maxLength={48} aria-label={t("settings.themeName")} />
        <Button tone="primary" icon="save" disabled={!draft.name.trim()} onClick={save}>
          {t("common.save")}
        </Button>
      </div>
      <Show when={report() && (!report()!.ok || report()!.cssRemoved?.length)}>
        <Callout tone={report()!.ok ? "warn" : "danger"} title={report()!.ok ? t("settings.cssCleaned") : t("settings.themeProblems")}>
          <ul>
            <For each={[...report()!.errors, ...report()!.warnings]}>{(e) => <li>{e.path ? `${e.path}: ${e.message}` : e.message}</li>}</For>
            <For each={report()!.cssRemoved ?? []}>{(e) => <li>{[e.what ?? e.text, e.reason].filter(Boolean).join(": ")}</li>}</For>
          </ul>
        </Callout>
      </Show>

      <Group title={t("settings.base")} hint={t("settings.baseHint")}>
        <Setting title={t("settings.accent")}>
          <label class="editor-token">
            <span class="mono muted">{seed().accent}</span>
            <input type="color" value={seed().accent} onInput={(e) => setDraft("seed", "accent", e.currentTarget.value)} />
          </label>
        </Setting>
        <Setting title={t("settings.greyHue")} hint={t("settings.greyHueHint")}>
          <Switch checked={draft.seed.hue === undefined} label={t("settings.greyHue")} onChange={(v) => setDraft("seed", "hue", v ? undefined : 220)} />
          <div style={{ width: "200px" }}>
            <Show when={draft.seed.hue !== undefined}>
              <Slider label={t("settings.greyHue")} min={0} max={360} value={draft.seed.hue ?? 0} onInput={(v) => setDraft("seed", "hue", v)} />
            </Show>
          </div>
        </Setting>
        <Setting title={t("settings.tint")} hint={t("settings.tintHint")}>
          <div style={{ width: "260px" }}>
            <Slider label={t("settings.tint")} min={0} max={1} step={0.01} value={seed().tint} onInput={(v) => setDraft("seed", "tint", v)} />
          </div>
        </Setting>
        <Setting title={t("settings.contrast")} hint={t("settings.contrastHint")}>
          <div style={{ width: "260px" }}>
            <Slider label={t("settings.contrast")} min={0} max={1} step={0.01} value={seed().contrast} onInput={(v) => setDraft("seed", "contrast", v)} />
          </div>
        </Setting>
        <Setting title={t("settings.corners")} hint={`${radius()} px`}>
          <div style={{ width: "260px" }}>
            <Slider label={t("settings.corners")} min={0} max={28} value={radius()} onInput={setRadius} />
          </div>
        </Setting>
        <Setting title={t("settings.black")} hint={t("settings.blackHint")}>
          <Switch checked={!!draft.seed.black} label={t("settings.black")} onChange={(v) => setDraft("seed", "black", v || undefined)} />
        </Setting>
        <Setting title={t("settings.styleBlocks")} hint={t("settings.styleBlocksHint")}>
          <Switch checked={draft.style === "blocks"} label={t("settings.styleBlocks")} onChange={(v) => setDraft("style", v ? "blocks" : "classic")} />
        </Setting>
      </Group>

      <Group
        title={t("settings.everyColor")}
        hint={t("settings.everyColorHint")}
        end={
          <Segmented
            label={t("onboarding.mode")}
            value={mode()}
            onChange={(m) => {
              setMode(m);
              if (!draft.modes.includes(m)) setDraft("modes", [...draft.modes, m]);
            }}
            options={[
              { value: "dark", label: t("onboarding.modeDark"), icon: "moon" },
              { value: "light", label: t("onboarding.modeLight"), icon: "sun" },
            ]}
          />
        }
      >
        <div class="editor-tokens" style={{ padding: "16px 18px" }}>
          <For each={COLOR_TOKENS.filter((n) => !["--p-scrim", "--p-shadow"].includes(n))}>
            {(name) => {
              const value = () => token(name) ?? derived()[name]!;
              return (
                <div class="editor-token">
                  <input type="color" aria-label={name} value={isHex(value()) ? value() : "#808080"} onInput={(e) => setToken(mode(), name, e.currentTarget.value)} />
                  <span class="grow">
                    {t(`settings.token_${name.slice(4).replace(/-/g, "_")}`)}
                    <span class="mono muted" style={{ display: "block", "font-size": "0.7rem" }}>
                      {name}
                    </span>
                  </span>
                  <Show when={token(name)}>
                    <Button tone="ghost" size="s" icon="undo-2" tip={t("settings.followBase")} onClick={() => setToken(mode(), name, undefined)} />
                  </Show>
                </div>
              );
            }}
          </For>
        </div>
      </Group>

      <Group title={t("settings.css")} hint={t("settings.cssHint")} bare>
        <textarea class="field mono" rows={8} spellcheck={false} value={draft.css ?? ""} placeholder={'[data-part="dock"] {\n  --p-radius-m: 4px;\n}'} onInput={(e) => setDraft("css", e.currentTarget.value || undefined)} />
      </Group>
      <Show when={themes().some((x) => x.id === draft.id && x.builtin)}>
        <Callout>{t("settings.builtinCopy")}</Callout>
      </Show>
    </div>
  );
}
