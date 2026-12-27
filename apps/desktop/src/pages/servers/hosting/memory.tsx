// How much memory to give a server, and why.
import { Show } from "solid-js";
import type { Software } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { Button, Slider } from "../../../ui/kit";
import { memory, takes } from "./shared";

// The core uses these two rules when a server is made without a size (`flags.rs`, `recommend.rs`)
// but has no method that tells the result beforehand.
const most = (total: number) => Math.min(24 * 1024, Math.max(total - (2048 + Math.floor((total * 15) / 100)) - 1024, Math.floor((total * 35) / 100)));
const suggested = (total: number, software: Software, mods: number) => {
  const want = takes(software) === "mods" ? 3072 + Math.min(mods * 16, 5120) : 2048;
  return Math.floor(Math.min(want, Math.max(1024, Math.floor(most(total) / 2))) / 256) * 256;
};

export function MemoryField(props: { value: number | undefined; software: Software; mods?: number; onInput?: (mb: number) => void; onCommit?: (mb: number) => void }) {
  const info = useQuery("app.info");
  const total = () => info()?.totalRamMb ?? 8192;
  const max = () => Math.max(1024, Math.floor(most(total()) / 256) * 256);
  const good = () => suggested(total(), props.software, props.mods ?? 0);
  const value = () => props.value ?? good();
  const take = (mb: number) => (props.onInput?.(mb), props.onCommit?.(mb));
  const why = () => {
    if (value() > good() * 2) return t("hosting.memWhy_much");
    if (value() < good() && value() < 2048) return t("hosting.memWhy_little");
    return takes(props.software) === "mods" ? t("hosting.memWhy_mods") : t("hosting.memWhy_plain");
  };
  return (
    <div class="hst-memory">
      <div class="row">
        <Slider label={t("hosting.memory")} value={Math.min(value(), max())} min={1024} max={max()} step={256} onInput={props.onInput} onCommit={props.onCommit} />
        <b class="num">{memory(value())}</b>
      </div>
      <div class="row between hst-memory-why">
        <span class="hint">{why()}</span>
        <Show when={value() !== good() && info()}>
          <Button size="s" tone="ghost" icon="rotate-ccw" onClick={() => take(good())}>
            {t("hosting.memRecommended", { size: memory(good()) })}
          </Button>
        </Show>
      </div>
    </div>
  );
}
