import { createSignal, For, lazy, onCleanup, onMount, Show, Suspense } from "solid-js";
import { call } from "../../api/client";
import { pickFile, saveFile } from "../../lib/files";
import { t } from "../../lib/i18n";
import { chooseTheme, loadThemes, refreshLook, setUi, themes, ui } from "../../lib/state";
import { toTrash } from "../../lib/trash";
import { effectiveMode, seedOf } from "../../theme/apply";
import { ACCENTS, buildPalette, DEFAULT_SEED } from "../../theme/palette";
import type { Theme } from "../../theme/themes";
import { Button, confirm, Icon, MenuButton, Segmented, Setting, Slider, Switch, toast } from "../../ui/kit";
import { GalleryButton } from "./gallery";
import { Group } from "./parts";

const Editor = lazy(() => import("./ThemeEditor"));

/** A miniature painted with the theme's own palette, without applying it. */
export function ThemeArt(props: { theme: Theme }) {
  const p = () => {
    const look = { theme: props.theme, mode: ui().mode, accent: props.theme.builtin ? ui().accent : null };
    const mode = effectiveMode(look);
    return { ...buildPalette(seedOf(look), mode), ...props.theme.tokens?.all, ...props.theme.tokens?.[mode] } as Record<string, string>;
  };
  return (
    <div class="theme-art" data-look={props.theme.style} style={{ background: p()["--p-bg"] }} aria-hidden="true">
      <i style={{ "grid-area": "d", background: p()["--p-accent-soft"] }} />
      <i style={{ "grid-area": "h", background: p()["--p-accent"] }} />
      <i style={{ "grid-area": "c", background: p()["--p-card"], display: "grid", "place-content": "center start", gap: "5px", padding: "0 9px" }}>
        <i style={{ width: "62px", height: "5px", background: p()["--p-ink"] }} />
        <i style={{ width: "40px", height: "5px", background: p()["--p-ink-3"] }} />
      </i>
    </div>
  );
}

const newId = (base: string) => {
  const slug = base.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") || "theme";
  let id = slug;
  for (let n = 2; themes().some((x) => x.id === id); n++) id = `${slug}-${n}`;
  return id;
};

export default function Appearance() {
  const [editing, setEditing] = createSignal<Theme>();
  onMount(() => void loadThemes().then(refreshLook));
  onCleanup(refreshLook);

  const importTheme = async () => {
    const path = await pickFile({ title: t("settings.importTheme"), extensions: ["json", "pumicetheme"] });
    if (!path) return;
    const r = await call("themes.import", { source: path, overwrite: true });
    await loadThemes();
    await chooseTheme(r.theme.id);
    toast({ tone: "ok", title: t("settings.themeImported") });
  };
  const copyOf = async (x: Theme): Promise<Theme> => {
    const name = t("settings.copyOf", { name: x.name });
    const full = x.builtin ? x : ((await call("themes.get", { id: x.id })).theme as Theme);
    const { builtin: _b, plugin: _p, ...rest } = full;
    return { ...rest, id: newId(name), name, author: "", seed: { ...seedOf({ theme: x, mode: ui().mode, accent: x.builtin ? ui().accent : null }) } };
  };
  const exportTheme = async (x: Theme) => {
    const path = await saveFile({ title: t("settings.exportTheme"), name: `${x.id}.pumice-theme.json`, extension: "json" });
    if (!path) return;
    await call("themes.export", { id: x.id, path });
    toast({ tone: "ok", title: t("settings.themeExported") });
  };
  const removeTheme = async (x: Theme) => {
    if (!(await confirm({ title: t("settings.deleteTheme", { name: x.name }), confirm: t("shell.moveToTrash"), tone: "danger" }))) return;
    if (ui().theme === x.id) await chooseTheme("pumice");
    await toTrash("themes.delete", { id: x.id });
    await loadThemes();
  };
  const current = () => ui().accent ?? DEFAULT_SEED.accent;

  return (
    <Show
      when={!editing()}
      fallback={
        <Suspense>
          <Editor
            theme={editing()!}
            onClose={() => {
              setEditing();
              refreshLook();
            }}
          />
        </Suspense>
      }
    >
      <Group
        title={t("settings.theme")}
        hint={t("settings.themeHint")}
        bare
        end={
          <div class="row gap-s">
            <GalleryButton />
            <Button size="s" icon="file-input" onClick={importTheme}>
              {t("common.import")}
            </Button>
            <Button size="s" tone="soft" icon="paintbrush" onClick={async () => void setEditing(await copyOf(themes().find((x) => x.id === ui().theme)!))}>
              {t("settings.createTheme")}
            </Button>
          </div>
        }
      >
        <div class="themes" role="radiogroup" aria-label={t("settings.theme")}>
          <For each={themes()}>
            {(x) => (
              <div class="theme" data-on={ui().theme === x.id ? "" : undefined}>
                <button type="button" class="pick" role="radio" aria-checked={ui().theme === x.id} aria-label={x.name} onClick={() => void chooseTheme(x.id)} />
                <ThemeArt theme={x} />
                <div class="row gap-s">
                  <div class="grow">
                    <b class="truncate" style={{ display: "block" }}>
                      {x.name}
                    </b>
                    <span class="muted clamp-2" style={{ "font-size": "var(--p-text-xs)" }}>
                      {x.builtin ? t(`settings.theme_${x.id}`) : x.description || x.author || ""}
                    </span>
                  </div>
                  <MenuButton
                    tone="ghost"
                    size="s"
                    icon="ellipsis-vertical"
                    tip={t("common.more")}
                    items={() => [
                      !x.builtin && !x.plugin && { label: t("common.edit"), icon: "pencil", onSelect: async () => void setEditing(((await call("themes.get", { id: x.id })).theme as Theme)) },
                      { label: t("common.duplicate"), icon: "copy", onSelect: async () => void setEditing(await copyOf(x)) },
                      !x.builtin && { label: t("common.export"), icon: "file-up", onSelect: () => exportTheme(x) },
                      !x.builtin && !x.plugin && { label: t("common.delete"), icon: "trash-2", tone: "danger", onSelect: () => removeTheme(x) },
                    ]}
                  />
                </div>
              </div>
            )}
          </For>
        </div>
      </Group>

      <Group title={t("settings.color")}>
        <Setting title={t("settings.accent")} hint={t("settings.accentHint")} stack>
          <div class="swatches" role="radiogroup" aria-label={t("settings.accent")}>
            <For each={ACCENTS}>
              {(a) => (
                <button type="button" role="radio" aria-checked={current() === a.hex} aria-label={t(`onboarding.color_${a.id}`)} title={t(`onboarding.color_${a.id}`)} style={{ background: a.hex }} onClick={() => void setUi({ accent: a.hex })}>
                  <Show when={current() === a.hex}>
                    <Icon name="check" />
                  </Show>
                </button>
              )}
            </For>
            <label
              data-on={!ACCENTS.some((a) => a.hex === current()) ? "" : undefined}
              title={t("onboarding.colorCustom")}
              style={{ background: ACCENTS.some((a) => a.hex === current()) ? "conic-gradient(from 90deg, #e5484d, #f5b83d, #2fb35c, #35b6d8, #4c7df0, #9d74e8, #ec6fa4, #e5484d)" : current() }}
            >
              <Icon name="pipette" />
              <input type="color" value={current()} aria-label={t("onboarding.colorCustom")} onInput={(e) => void setUi({ accent: e.currentTarget.value })} />
            </label>
          </div>
        </Setting>
        <Setting title={t("onboarding.mode")} hint={t("settings.modeHint")}>
          <Segmented
            label={t("onboarding.mode")}
            value={ui().mode}
            onChange={(mode) => void setUi({ mode })}
            options={[
              { value: "auto", label: t("onboarding.modeAuto"), icon: "monitor" },
              { value: "dark", label: t("onboarding.modeDark"), icon: "moon" },
              { value: "light", label: t("onboarding.modeLight"), icon: "sun" },
            ]}
          />
        </Setting>
      </Group>

      <Group title={t("settings.comfort")}>
        <Setting title={t("settings.density")} hint={t("settings.densityHint")}>
          <Segmented
            label={t("settings.density")}
            value={ui().density}
            onChange={(density) => void setUi({ density })}
            options={(["compact", "cozy", "roomy"] as const).map((v) => ({ value: v, label: t(`settings.density_${v}`) }))}
          />
        </Setting>
        <Setting title={t("settings.scale")} hint={`${Math.round(ui().scale * 100)}%`}>
          <div style={{ width: "220px" }}>
            <Slider label={t("settings.scale")} min={0.8} max={1.4} step={0.05} value={ui().scale} onCommit={(scale) => void setUi({ scale })} />
          </div>
        </Setting>
        <Setting title={t("settings.motion")} hint={t("settings.motionHint")}>
          <Switch checked={ui().motion === "full"} label={t("settings.motion")} onChange={(v) => setUi({ motion: v ? "full" : "off" })} />
        </Setting>
        <Setting title={t("settings.gameTextures")} hint={t("settings.gameTexturesHint")}>
          <Switch checked={ui().gameTextures} label={t("settings.gameTextures")} onChange={(v) => setUi({ gameTextures: v })} />
        </Setting>
      </Group>
    </Show>
  );
}
