// The one button that matters, in every state the game can be in.
import { createSignal, Match, onCleanup, Show, Switch } from "solid-js";
import { duration, t } from "../../lib/i18n";
import { gameOf, taskFor } from "../../lib/state";
import { play, stop } from "../../shell/actions";
import { Button } from "../../ui/kit";
import type { InstData } from "./data";

/** Seconds since a moment. Only ticks while somebody can see it. */
export function useElapsed(since: () => number | null | undefined) {
  const [now, setNow] = createSignal(Date.now());
  const id = setInterval(() => document.visibilityState === "visible" && setNow(Date.now()), 1000);
  onCleanup(() => clearInterval(id));
  return () => Math.max(0, Math.round((now() - (since() ?? now())) / 1000));
}

export function PlayButton(props: { d: InstData; size: "s" | "l" }) {
  const game = () => gameOf(props.d.id);
  const work = () => taskFor(props.d.id, "instance.");
  const label = () => {
    const s = props.d.inst().state;
    if (props.size === "s") return t("common.play");
    return t(s === "not_installed" ? "instance.installPlay" : s === "broken" ? "instance.repairPlay" : "common.play");
  };
  return (
    <Switch
      fallback={
        <Button class="ins-play" tone="primary" size={props.size} icon="play" onClick={() => play(props.d.id)}>
          {label()}
        </Button>
      }
    >
      <Match when={work()}>
        <Button class="ins-play" tone="primary" size={props.size} busy>
          {work()!.progress == null ? t("instance.preparing") : t("instance.percent", { n: Math.floor(work()!.progress! * 100) })}
        </Button>
      </Match>
      <Match when={game()}>
        {(g) => (
          <Button class="ins-play" size={props.size} icon="circle-stop" onClick={() => stop(props.d.id)}>
            <Show when={g().phase === "running"} fallback={g().phase === "preparing" ? t("common.cancel") : t("shell.loadingGame")}>
              {t("common.stop")}
              <Show when={props.size === "l"}>
                <Clock since={g().readyAt ?? g().startedAt} />
              </Show>
            </Show>
          </Button>
        )}
      </Match>
    </Switch>
  );
}

function Clock(props: { since: number }) {
  const secs = useElapsed(() => props.since);
  return <span class="ins-clock num">{duration(secs())}</span>;
}
