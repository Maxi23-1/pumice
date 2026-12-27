// Themes other people made, each with a small launcher painted in its colours.
import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { ThemeDetail, ThemeEntryIndex } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { themes, ui } from "../../../lib/state";
import { variablesOf } from "../../../theme/apply";
import type { Theme } from "../../../theme/themes";
import { Badge, Button, Callout, Dialog, Empty, Icon, prompt, SearchField, Segmented, Skeleton } from "../../../ui/kit";
import { Block, Logo } from "../../../ui/art";
import { Landscape } from "../../../ui/landscape";

type Entry = ThemeEntryIndex["items"][number];
type Mode = "dark" | "light";

export default function Gallery(props: { onClose: () => void; onTry: (d: ThemeDetail, fresh: boolean) => Promise<void>; trying?: string }) {
  const q = useQuery("themes.gallery", () => ({}));
  const [mode, setMode] = createSignal<Mode>(document.documentElement.dataset.mode === "light" ? "light" : "dark");
  const [text, setText] = createSignal("");
  const [busy, setBusy] = createSignal<string>();
  const shown = createMemo(() => {
    const f = text().trim().toLowerCase();
    return (q()?.items ?? []).filter((x) => !f || `${x.name} ${x.author ?? ""} ${x.description ?? ""}`.toLowerCase().includes(f));
  });
  const has = (id: string) => themes().some((x) => x.id === id);
  const attempt = async (x: Entry) => {
    setBusy(x.id);
    try {
      const fresh = !has(x.id);
      await props.onTry(await call("themes.install", { id: x.id }), fresh);
    } finally {
      setBusy();
    }
  };
  const fromLink = async () => {
    const source = await prompt({
      title: t("plugins.gallery.fromLink"),
      label: t("plugins.gallery.linkLabel"),
      placeholder: "https://",
      confirm: t("plugins.gallery.try"),
      validate: (v) => (/^https:\/\/\S+\.\S+/.test(v.trim()) ? undefined : t("plugins.linkBad")),
    });
    if (!source) return;
    const before = new Set(themes().map((x) => x.id));
    const d = await call("themes.import", { source, overwrite: true });
    await props.onTry(d, !before.has(d.theme.id));
  };
  return (
    <Dialog
      open
      width={1000}
      title={t("plugins.gallery.title")}
      onClose={props.onClose}
      footer={
        <>
          <Button icon="link" style={{ "margin-inline-end": "auto" }} onClick={fromLink}>
            {t("plugins.gallery.fromLink")}
          </Button>
          <Button onClick={props.onClose}>{t("common.close")}</Button>
        </>
      }
    >
      <div class="col">
        <Show when={q()?.items.length}>
          <div class="row">
            <SearchField value={text()} onInput={setText} placeholder={t("plugins.gallery.search")} fieldClass="grow" />
            <Segmented
              label={t("plugins.gallery.mode")}
              value={mode()}
              onChange={setMode}
              options={[
                { value: "dark", label: t("plugins.gallery.dark"), icon: "moon" },
                { value: "light", label: t("plugins.gallery.light"), icon: "sun" },
              ]}
            />
          </div>
        </Show>
        <Show
          when={!q.error()}
          fallback={
            <Empty
              icon="cloud-off"
              title={t("plugins.offline")}
              actions={
                <Button icon="rotate-cw" onClick={() => q.refetch()}>
                  {t("common.retry")}
                </Button>
              }
            >
              {t("plugins.gallery.offlineHint")}
            </Empty>
          }
        >
          <Show
            when={q()}
            fallback={
              <div class="tg-grid">
                <For each={[1, 2, 3, 4, 5, 6]}>{() => <Skeleton h="248px" r="18px" />}</For>
              </div>
            }
          >
            <Show when={q()!.status === "expired"}>
              <Callout tone="warn" title={t("plugins.expired")}>
                {t("plugins.expiredHint")}
              </Callout>
            </Show>
            <Show
              when={q()!.items.length}
              fallback={
                <Empty icon="palette" title={t("plugins.notOpen")}>
                  {t("plugins.gallery.notOpenHint")}
                </Empty>
              }
            >
              <Show when={q()!.status === "unsigned"}>
                <p class="muted">{t("plugins.gallery.unsigned")}</p>
              </Show>
              <div class="tg-grid">
                <For each={shown()} fallback={<Empty icon="search" title={t("common.noResults")} />}>
                  {(x) => (
                    <article class="tg-card" data-on={ui().theme === x.id ? "" : undefined}>
                      <Miniature entry={x} mode={mode()} />
                      <div class="tg-text">
                        <b class="truncate">{x.name}</b>
                        <span class="muted truncate">{x.author ? t("plugins.by", { author: x.author }) : t("plugins.noAuthor")}</span>
                        <p class="soft clamp-2">{x.description}</p>
                      </div>
                      <div class="row between gap-s">
                        <div class="row gap-s">
                          <Show when={x.modes.length === 1}>
                            <Badge icon={x.modes[0] === "dark" ? "moon" : "sun"}>{t(`plugins.gallery.only_${x.modes[0]}`)}</Badge>
                          </Show>
                          <Show when={x.style === "blocks"}>
                            <Badge icon="blocks">{t("plugins.gallery.blocks")}</Badge>
                          </Show>
                        </div>
                        <Show
                          when={ui().theme !== x.id}
                          fallback={
                            <Badge tone="ok" icon="check">
                              {t("plugins.gallery.inUse")}
                            </Badge>
                          }
                        >
                          <Button size="s" tone="soft" icon={has(x.id) ? "check" : "eye"} busy={busy() === x.id} disabled={!!busy() || q()!.status === "expired"} onClick={() => attempt(x)}>
                            {has(x.id) ? t("plugins.gallery.use") : t("plugins.gallery.try")}
                          </Button>
                        </Show>
                      </div>
                    </article>
                  )}
                </For>
              </div>
            </Show>
          </Show>
        </Show>
      </div>
    </Dialog>
  );
}

/** The colours come from the seed in the list, so nothing has to be downloaded to see them. */
function Miniature(props: { entry: Entry; mode: Mode }) {
  const mode = (): Mode => (props.entry.modes.includes(props.mode) ? props.mode : props.entry.modes[0]!);
  const vars = createMemo(() => {
    const theme = { pumiceTheme: 1, id: props.entry.id, name: props.entry.name, modes: props.entry.modes, style: props.entry.style ?? "classic", seed: { ...props.entry.seed, hue: props.entry.seed.hue ?? undefined, black: props.entry.seed.black ?? undefined } } as Theme;
    return variablesOf({ theme, mode: mode(), accent: null });
  });
  return (
    <div class="tg-mini" data-look={props.entry.style} style={vars()} aria-hidden="true">
      <div class="tg-dock">
        <Logo size={13} />
        <i data-on="" />
        <i />
        <i />
        <i />
      </div>
      <div class="tg-page">
        <div class="tg-hero">
          <Landscape seed={props.entry.id} block="meadow" night={mode() === "dark"} />
          <span>
            <Icon name="play" size={9} />
          </span>
        </div>
        <div class="tg-tiles">
          <For each={["stone", "ember", "gem"]}>
            {(b) => (
              <span>
                <Block name={b} size={18} />
                <s />
                <s />
              </span>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
