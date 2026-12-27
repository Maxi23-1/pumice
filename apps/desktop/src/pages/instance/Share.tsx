// Give this instance to somebody: a code for the chat, a file, or a list that friends keep following.
import { createMemo, For, Match, Show, Switch } from "solid-js";
import { useQuery } from "../../lib/query";
import { t } from "../../lib/i18n";
import { navigate, segments } from "../../lib/router";
import { Icon, type IconName } from "../../ui/kit";
import { useInst } from "./data";
import { Code } from "./share/Code";
import { File } from "./share/File";
import { Follow } from "./share/Follow";
import { Linked } from "./share/Linked";
import { createWhat } from "./share/What";
import "./share/share.css";

const WAYS = [
  ["code", "message-square"],
  ["file", "file-archive"],
  ["follow", "radio"],
] as const satisfies [string, IconName][];
type Way = (typeof WAYS)[number][0];

export default function Share() {
  const d = useInst();
  const way = createMemo<Way>(() => WAYS.find(([w]) => w === segments()[3])?.[0] ?? "code");
  // What is on disk, for the code and for followers. The file has its own list with other rules.
  const disk = useQuery("packs.exportPreview", () => ({ instance: d.id, format: "pumice", identify: false }), { on: (e) => e.type === "contentChanged" && e.instance === d.id });
  const what = createWhat(d, disk);
  const move = (e: KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const next = WAYS[(WAYS.findIndex(([w]) => w === way()) + step + WAYS.length) % WAYS.length]![0];
    navigate(d.at(`share/${next}`), { replace: true });
    (e.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-way="${next}"]`)?.focus();
  };
  return (
    <div class="sh">
      <Show when={d.inst().pack}>{(p) => <Linked pack={p()} />}</Show>
      <div class="sh-ways" role="radiogroup" aria-label={t("share.how")} onKeyDown={move}>
        <For each={WAYS}>
          {([w, icon]) => (
            <button type="button" role="radio" class="card" data-hover data-way={w} aria-checked={way() === w} tabindex={way() === w ? 0 : -1} onClick={() => navigate(d.at(`share/${w}`), { replace: true })}>
              <span class="sh-way-icon">
                <Icon name={icon} size={24} />
              </span>
              <span>
                <b>{t(`share.way_${w}`)}</b>
                <span class="soft">{t(`share.way_${w}Hint`)}</span>
              </span>
            </button>
          )}
        </For>
      </div>
      <Switch>
        <Match when={way() === "code"}>
          <Code what={what} />
        </Match>
        <Match when={way() === "file"}>
          <File />
        </Match>
        <Match when={way() === "follow"}>
          <Follow what={what} />
        </Match>
      </Switch>
    </div>
  );
}
