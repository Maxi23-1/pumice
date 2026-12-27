// Texts and sounds of a texture pack.
import { createMemo, createSignal, onCleanup, Show } from "solid-js";
import { assetUrl, call } from "../../../api/client";
import type { StudioText } from "../../../api/types";
import { pickFile } from "../../../lib/files";
import { num, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { language as uiLanguage } from "../../../lib/i18n";
import { Button, Callout, Empty, ErrorNote, SearchField, Select, Skeleton, Switch, TextField, toastError, VirtualList } from "../../../ui/kit";
import { fileUrl, touched } from "./model";
import { reset } from "./Pack";

const LOCALES: Record<string, string> = { en: "en_us", es: "es_es", de: "de_de", fr: "fr_fr", pt: "pt_br" };
const localeName = (code: string) => {
  const [l, r] = code.split("_");
  try {
    return new Intl.DisplayNames([uiLanguage()], { type: "language" }).of(r && /^[a-z]{2}$/.test(r) ? `${l}-${r.toUpperCase()}` : l!) ?? code;
  } catch {
    return code;
  }
};

export function Texts(props: { id: string }) {
  const [language, setLanguage] = createSignal(LOCALES[uiLanguage().split("-")[0]!] ?? "en_us");
  const [search, setSearch] = createSignal("");
  const [only, setOnly] = createSignal(false);
  const texts = useQuery("studio.texts", () => ({ id: props.id, language: language(), search: search(), changed: only(), limit: 400 }), { debounce: 180 });
  const languages = createMemo(() => [...new Set([language(), "en_us", ...(texts()?.languages ?? [])])].map((v) => ({ value: v, label: localeName(v), hint: v })).sort((a, b) => a.label.localeCompare(b.label)));
  const set = async (row: StudioText, text: string | null) => {
    if ((text ?? row.original) === (row.text ?? row.original)) return;
    try {
      await call("studio.setText", { id: props.id, language: language(), key: row.key, text: text === row.original || text === "" ? null : text });
      await texts.refetch();
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <div class="col">
      <div class="tx-tools">
        <SearchField value={search()} onInput={setSearch} placeholder={t("tools.tex.textSearch")} fieldClass="grow" />
        <Select icon="languages" label={t("tools.tex.language")} value={language()} onChange={setLanguage} options={languages()} searchable style={{ width: "210px" }} />
        <div class="row gap-s">
          <Switch checked={only()} label={t("tools.tex.onlyChanged")} onChange={setOnly} />
          <span>{t("tools.tex.onlyChanged")}</span>
        </div>
      </div>
      <p class="muted">{t(texts()?.english && language() !== "en_us" ? "tools.tex.textsEnglish" : "tools.tex.textsHint")}</p>
      <Show when={!texts.error()} fallback={<ErrorNote error={texts.error()} retry={texts.refetch} />}>
        <Show when={texts()} fallback={<Skeleton h="320px" r="18px" />}>
          <Show when={texts()!.items.length} fallback={<Empty icon="type" title={t(only() ? "tools.tex.nothingYet" : "common.noResults")} />}>
            <div class="list">
              <VirtualList items={texts()!.items} rowHeight={58}>
                {(row) => (
                  <div class="list-row tx-text" data-changed={row.text != null ? "" : undefined}>
                    <div class="tx-text-was">
                      <b class="truncate">{row.original || row.key}</b>
                      <span class="muted truncate mono">{row.key}</span>
                    </div>
                    <TextField value={row.text ?? ""} placeholder={row.original} aria-label={row.original || row.key} fieldClass="grow" onCommit={(v) => void set(row, v)} />
                    <Button tone="ghost" size="s" icon="rotate-ccw" tip={t("tools.tex.backToOriginal")} disabled={row.text == null} onClick={() => set(row, null)} />
                  </div>
                )}
              </VirtualList>
            </div>
            <Show when={texts()!.total > texts()!.items.length}>
              <p class="muted">{t("tools.tex.moreTexts", { n: num(texts()!.total - texts()!.items.length) })}</p>
            </Show>
          </Show>
        </Show>
      </Show>
    </div>
  );
}

export function Sounds(props: { id: string; version: string }) {
  const sounds = useQuery("studio.sounds", () => ({ id: props.id }), { on: touched });
  const [search, setSearch] = createSignal("");
  const [playing, setPlaying] = createSignal<string>();
  const short = (p: string) => p.slice("assets/minecraft/sounds/".length, -4);
  const changed = createMemo(() => new Set(sounds()?.changed ?? []));
  const shown = createMemo(() => {
    const words = search().toLowerCase().split(/\s+/).filter(Boolean);
    return (sounds()?.items ?? []).filter((p) => words.every((w) => p.includes(w))).sort((a, b) => Number(changed().has(b)) - Number(changed().has(a)));
  });
  let audio: HTMLAudioElement | undefined;
  const stop = () => {
    audio?.pause();
    setPlaying();
  };
  onCleanup(stop);
  const play = (p: string) => {
    if (playing() === p) return stop();
    stop();
    audio = new Audio(assetUrl(fileUrl(props.id, "now", p, `t=${Date.now()}`)));
    audio.onended = stop;
    audio.onerror = stop;
    setPlaying(p);
    void audio.play().catch(stop);
  };
  const replace = async (path: string) => {
    const file = await pickFile({ title: t("tools.tex.soundFile"), extensions: ["ogg"] });
    if (!file) return;
    try {
      await call("studio.replace", { id: props.id, path, file });
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <div class="col">
      <Show when={sounds() && !sounds()!.available}>
        <Callout tone="info" title={t("tools.tex.noSounds")}>
          {t("tools.tex.noSoundsBody", { version: props.version })}
        </Callout>
      </Show>
      <Show when={!sounds.error()} fallback={<ErrorNote error={sounds.error()} retry={sounds.refetch} />}>
        <Show when={sounds()} fallback={<Skeleton h="320px" r="18px" />}>
          <Show when={sounds()!.items.length}>
            <div class="tx-tools">
              <SearchField value={search()} onInput={setSearch} placeholder={t("tools.tex.soundSearch")} fieldClass="grow" />
            </div>
            <p class="muted">{t("tools.tex.soundsHint")}</p>
            <Show when={shown().length} fallback={<Empty icon="volume-2" title={t("common.noResults")} />}>
              <div class="list">
                <VirtualList items={shown()} rowHeight={52}>
                  {(p) => (
                    <div class="list-row tx-text" data-changed={changed().has(p) ? "" : undefined}>
                      <Button tone="ghost" size="s" icon={playing() === p ? "circle-stop" : "play"} tip={t("tools.merge.listen")} onClick={() => play(p)} />
                      <div class="grow">
                        <b class="truncate">{short(p).split("/").pop()!.replace(/_/g, " ")}</b>
                        <span class="muted truncate mono">{short(p)}</span>
                      </div>
                      <Show when={changed().has(p)}>
                        <Button tone="ghost" size="s" icon="rotate-ccw" tip={t("tools.tex.backToOriginal")} onClick={() => reset(props.id, [p])} />
                      </Show>
                      <Button size="s" icon="replace" onClick={() => replace(p)}>
                        {t("tools.tex.change")}
                      </Button>
                    </div>
                  )}
                </VirtualList>
              </div>
            </Show>
          </Show>
        </Show>
      </Show>
    </div>
  );
}
