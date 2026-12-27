// Which version of Rust Edition: the newest, or a certain one. For the dialog that creates instances and
// for the settings of an instance.
import { createSignal, Show } from "solid-js";
import type { HorizonBuild } from "../api/types";
import { bytes, date, t } from "../lib/i18n";
import { useQuery } from "../lib/query";
import { ErrorNote, Icon, Select, Skeleton } from "../ui/kit";
import "./rust-version.css";

const day = (b: HorizonBuild) => {
  const [y, m, d] = b.date.split("-").map(Number);
  return date(new Date(y!, m! - 1, d, 12).getTime());
};

/** `value` is the `id` of a build. Without it the instance follows the newest one. */
export function RustVersion(props: { value?: string; onChange: (build: string | undefined) => void }) {
  const builds = useQuery("horizon.builds");
  const [open, setOpen] = createSignal(false);
  const certain = () => open() || props.value !== undefined;
  const newest = () => builds()?.find((b) => b.latest);
  const hint = (b: HorizonBuild) =>
    [b.minecraft && `Minecraft ${b.minecraft}`, b.latest && t("rust.newest"), b.installed ? t("rust.installed") : b.downloadSize && bytes(b.downloadSize)].filter(Boolean).join(" · ");
  return (
    <div class="rust-pick">
      <div class="rust-pick-ways" role="radiogroup" aria-label={t("rust.version")}>
        <button
          type="button"
          role="radio"
          aria-checked={!certain()}
          onClick={() => {
            setOpen(false);
            props.onChange(undefined);
          }}
        >
          <Icon name="sparkles" size={20} />
          <span>
            <b>{t("rust.newestTitle")}</b>
            <span class="muted">{t("rust.newestHint")}</span>
            <Show when={newest()}>
              {(b) => (
                <span class="muted num">
                  {day(b())} · {b().number}
                  <Show when={b().minecraft}> · Minecraft {b().minecraft}</Show>
                </span>
              )}
            </Show>
          </span>
        </button>
        <button type="button" role="radio" aria-checked={certain()} onClick={() => setOpen(true)}>
          <Icon name="pin" size={20} />
          <span>
            <b>{t("rust.certainTitle")}</b>
            <span class="muted">{t("rust.certainHint")}</span>
          </span>
        </button>
      </div>
      <Show when={builds.error()}>
        <ErrorNote error={builds.error()} retry={builds.refetch} />
      </Show>
      <Show when={certain() && !builds.error()}>
        <Show when={builds()} fallback={<Skeleton h="38px" r="12px" />}>
          <Select
            value={props.value}
            label={t("rust.version")}
            placeholder={t("rust.chooseVersion")}
            options={builds()!.map((b) => ({ value: b.id, label: `${day(b)} · ${b.number}`, hint: hint(b) }))}
            onChange={(v) => props.onChange(v)}
          />
          <p class="hint">{t("rust.oldOnes")}</p>
        </Show>
      </Show>
    </div>
  );
}
