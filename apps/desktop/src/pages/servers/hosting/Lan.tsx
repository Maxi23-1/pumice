// Sharing a world that is open in the game right now.
import { createSignal, For, lazy, onMount, Show, Suspense } from "solid-js";
import { call } from "../../../api/client";
import type { LanGame, TunnelStatus } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { Button, Dialog, ErrorNote, Icon, Skeleton, Spinner } from "../../../ui/kit";
import { openDialog } from "../../worlds/shared";

const Friends = lazy(() => import("./Friends"));
const TunnelCard = lazy(() => import("./Friends").then((m) => ({ default: m.TunnelCard })));

export const WorldShared = (props: { tunnel: TunnelStatus }) => (
  <Suspense fallback={<Skeleton h="150px" r="var(--p-radius-l)" />}>
    <TunnelCard tunnel={props.tunnel} target={{ port: props.tunnel.port }} />
  </Suspense>
);

export const shareWorld = () => openDialog((close) => <ShareWorld close={close} />);

function ShareWorld(props: { close: () => void }) {
  const [games, setGames] = createSignal<LanGame[]>();
  const [error, setError] = createSignal<unknown>();
  const [busy, setBusy] = createSignal(false);
  const [game, setGame] = createSignal<LanGame>();
  const look = async () => {
    setBusy(true);
    setError();
    try {
      setGames(await call("tunnels.lanGames"));
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  onMount(look);
  const mine = () => games()?.filter((g) => g.mine) ?? [];
  const theirs = () => games()?.filter((g) => !g.mine) ?? [];
  return (
    <Dialog
      open
      width={game() ? 860 : 560}
      title={game() ? game()!.name : t("hosting.lanFind")}
      onClose={props.close}
      footer={
        <Show
          when={game()}
          fallback={
            <Button tone="primary" icon="radar" busy={busy()} onClick={look}>
              {t(busy() ? "hosting.lanLooking" : "hosting.lanAgain")}
            </Button>
          }
        >
          <Button icon="arrow-left" onClick={() => void setGame()}>
            {t("common.back")}
          </Button>
          <Button onClick={props.close}>{t("common.done")}</Button>
        </Show>
      }
    >
      <Show
        when={game()}
        fallback={
          <div class="col gap-l">
            <ol class="hst-how">
              <For each={[1, 2, 3]}>{(n) => <li>{t(`hosting.lanStep${n}`)}</li>}</For>
            </ol>
            <Show when={error()}>
              <ErrorNote error={error()} retry={look} />
            </Show>
            <Show when={busy() && !games()?.length}>
              <p class="row gap-s muted">
                <Spinner size={16} />
                {t("hosting.lanLooking")}
              </p>
            </Show>
            <Show when={games() && !mine().length && !busy()}>
              <p class="hst-none">
                <Icon name="search" />
                {t("hosting.lanNone")}
              </p>
            </Show>
            <Show when={mine().length}>
              <div class="list hst-pick">
                <For each={mine()}>
                  {(g) => (
                    <button type="button" class="list-row" data-hover onClick={() => setGame(g)}>
                      <span class="hst-round">
                        <Icon name="globe" />
                      </span>
                      <span class="grow">
                        <b class="truncate">{g.name}</b>
                        <span class="muted">{t("hosting.lanMine")}</span>
                      </span>
                      <Icon name="chevron-right" />
                    </button>
                  )}
                </For>
              </div>
            </Show>
            <Show when={theirs().length}>
              <p class="muted">{t("hosting.lanTheirs", { list: theirs().map((g) => g.name).join(", ") })}</p>
            </Show>
          </div>
        }
      >
        {(g) => (
          <Suspense fallback={<Skeleton h="300px" r="var(--p-radius-l)" />}>
            <Friends target={{ port: g().port }} />
          </Suspense>
        )}
      </Show>
    </Dialog>
  );
}
