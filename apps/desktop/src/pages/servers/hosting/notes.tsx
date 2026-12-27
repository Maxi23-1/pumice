// Cards above the tabs: what went wrong, what to do first, what came along from an instance.
import { createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { CreatedServer, ServerView } from "../../../api/types";
import { openExternal } from "../../../lib/files";
import { t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { tasks } from "../../../lib/state";
import { Button, Checkbox, Dialog, errorText, Icon, type IconName, Progress, toast } from "../../../ui/kit";
import { asError, deleteServer, fileTask, hasMods, run, startServer, type Tab, takes } from "./shared";
import { changeVersion } from "./version";

const EULA = "https://aka.ms/MinecraftEULA";

export function EulaDialog(props: { server: ServerView; close: () => void; onDone: () => void }) {
  const [yes, setYes] = createSignal(false);
  const accept = async () => {
    await call("hosting.acceptEula", { server: props.server.id, accept: yes() });
    props.close();
    props.onDone();
  };
  return (
    <Dialog
      open
      secure
      width={480}
      title={t("hosting.eulaTitle")}
      onClose={props.close}
      footer={
        <>
          <Button iconEnd="external-link" onClick={() => openExternal(EULA)}>
            {t("hosting.eulaRead")}
          </Button>
          <Button tone="primary" disabled={!yes()} onClick={accept}>
            {t("hosting.eulaConfirm")}
          </Button>
        </>
      }
    >
      <div class="col">
        <p class="soft">{t("hosting.eulaHint")}</p>
        <div class="hst-eula" data-on={yes() ? "" : undefined}>
          <Checkbox checked={yes()} onChange={setYes} label={t("hosting.eulaAccept")} />
          <b onClick={() => setYes(!yes())}>{t("hosting.eulaAccept")}</b>
        </div>
      </div>
    </Dialog>
  );
}

/** While the files arrive, and what to do when they did not. */
export function Setup(props: { server: ServerView }) {
  const s = () => props.server;
  const work = () => fileTask(s().id);
  // The reason is only known until Pumice closes; after that the card says it in general.
  const failed = () => tasks().find((x) => x.subject === s().id && x.kind.startsWith("hosting.files.") && x.state === "failed");
  const why = () => (failed()?.error ? errorText(asError(failed()!.error)) : undefined);
  const finish = () => run("hosting.changeVersion", { server: s().id });
  return (
    <Show
      when={!work()}
      fallback={
        <section class="card hst-setup" data-part="hosting-setup">
          <h2>{t("hosting.setupTitle")}</h2>
          <p class="soft">{tx(work()?.stage) || tx(work()?.title)}</p>
          <Progress value={work()?.progress} label={tx(work()?.title)} />
          <p class="muted">{t(s().software === "spigot" ? "hosting.setupSpigot" : "hosting.setupLeave")}</p>
        </section>
      }
    >
      <section class="hst-failure" data-part="hosting-setup" role="alert">
        <Icon name="life-buoy" size={28} />
        <div class="grow">
          <h2>{why()?.title ?? t("hosting.setupFailed")}</h2>
          <p>{why()?.hint}</p>
          <p>{t(s().fromInstance ? "hosting.setupFailedMods" : "hosting.setupFailedBody")}</p>
          <div class="row wrap gap-s">
            <Button tone="primary" icon="wrench" onClick={finish}>
              {t("hosting.finish")}
            </Button>
            <Button icon="box" onClick={() => changeVersion(s())}>
              {t("hosting.changeTitle")}
            </Button>
            <Button tone="ghost" icon="trash-2" onClick={() => deleteServer(s())}>
              {t("common.delete")}
            </Button>
          </div>
        </div>
      </section>
    </Show>
  );
}

/** Shown until the first start. */
export function NextSteps(props: { server: ServerView; go: (tab: Tab) => void }) {
  const accounts = useQuery("accounts.list");
  const players = useQuery("hosting.players", () => ({ server: props.server.id }));
  const me = () => accounts()?.find((a) => a.active) ?? accounts()?.[0];
  const isOp = () => !!players()?.ops.some((o) => o.name.toLowerCase() === me()?.name.toLowerCase());
  const makeOp = async () => {
    players.set(await call("hosting.playerAction", { server: props.server.id, player: me()!.name, action: "op" }));
    toast({ tone: "ok", title: t("hosting.nowOp", { name: me()!.name }) });
  };
  const kind = () => takes(props.server.software);
  const modded = () => hasMods(props.server.software);
  const Step = (p: { n: number; icon: IconName; title: string; body: string; action?: string; ok?: boolean; primary?: boolean; run?: () => unknown }) => (
    <li data-done={p.ok ? "" : undefined}>
      <span class="hst-step-n">
        <Show when={p.ok} fallback={p.n}>
          <Icon name="check" size={16} />
        </Show>
      </span>
      <span class="grow">
        <b>{p.title}</b>
        <span class="muted">{p.body}</span>
      </span>
      <Show when={p.action && !p.ok}>
        <Button size="s" tone={p.primary ? "soft" : "neutral"} icon={p.icon} onClick={() => p.run!()}>
          {p.action}
        </Button>
      </Show>
    </li>
  );
  return (
    <section class="card hst-next" data-part="hosting-next">
      <h2>{t("hosting.readyTitle")}</h2>
      <ol>
        <Step n={1} icon="power" title={t("hosting.next_start")} body={t("hosting.next_startBody")} action={t("hosting.start")} primary run={() => startServer(props.server)} />
        <Step n={2} icon="user-plus" title={t("hosting.next_friends")} body={t("hosting.next_friendsBody")} action={t("hosting.next_friendsAction")} run={() => props.go("friends")} />
        <Show when={me()}>
          {(a) => <Step n={3} icon="crown" title={t("hosting.next_op")} body={t("hosting.next_opBody")} action={t("hosting.next_opAction", { name: a().name })} ok={isOp()} run={makeOp} />}
        </Show>
        <Show when={kind() !== "nothing"}>
          <Step
            n={me() ? 4 : 3}
            icon="puzzle"
            title={t(modded() ? "hosting.next_mods" : "hosting.next_plugins")}
            body={t(modded() ? "hosting.next_modsBody" : "hosting.next_pluginsBody")}
            action={t(modded() ? "hosting.next_modsAction" : "hosting.next_pluginsAction")}
            run={() => props.go("content")}
          />
        </Show>
      </ol>
    </section>
  );
}

const [seen, setSeen] = createSignal<ReadonlySet<string>>(new Set());

/** Which mods of an instance came along and which stayed. Kept while the task is in the list of this session. */
export function WhatCame(props: { server: ServerView }) {
  const task = () => tasks().find((x) => x.subject === props.server.id && x.kind === "hosting.files.create" && x.state === "done");
  const r = () => task()?.result as CreatedServer | undefined;
  const [open, setOpen] = createSignal(false);
  const shown = () => (r() && !seen().has(task()!.id) && (r()!.experimental || r()!.mods.length + r()!.skipped.length + r()!.unsure.length > 0) ? r() : undefined);
  const groups = () =>
    (
      [
        ["unsure", "circle-help"],
        ["skipped", "circle-x"],
        ["mods", "circle-check"],
      ] as const
    ).filter(([k]) => shown()![k].length);
  return (
    <Show when={shown()}>
      {(x) => (
        <section class="card hst-came">
          <Icon name="package-check" size={26} />
          <div class="grow">
            <Show when={x().mods.length + x().skipped.length + x().unsure.length}>
              <h2>{t("hosting.cameTitle", { count: x().mods.length + x().unsure.length })}</h2>
              <p class="soft">
                {x().skipped.length ? `${t("hosting.cameSkipped", { count: x().skipped.length })} ` : ""}
                {x().unsure.length ? t("hosting.cameUnsure", { count: x().unsure.length }) : ""}
              </p>
            </Show>
            <Show when={x().experimental}>
              <p class="soft">{t("hosting.cameExperimental")}</p>
            </Show>
            <Show when={open()}>
              <For each={groups()}>
                {([k, icon]) => (
                  <div class="hst-came-group" data-kind={k}>
                    <b>
                      <Icon name={icon} size={16} />
                      {t(`hosting.came_${k}`)} <span class="muted num">{x()[k].length}</span>
                    </b>
                    <ul>
                      <For each={x()[k]}>
                        {(m) => (
                          <li>
                            {m.name}
                            <Show when={k !== "mods"}>
                              <span class="muted"> {tx(m.reason)}</span>
                            </Show>
                          </li>
                        )}
                      </For>
                    </ul>
                  </div>
                )}
              </For>
            </Show>
          </div>
          <Show when={groups().length}>
            <Button size="s" tone="ghost" iconEnd={open() ? "chevron-up" : "chevron-down"} aria-expanded={open()} onClick={() => void setOpen(!open())}>
              {t(open() ? "common.hide" : "common.details")}
            </Button>
          </Show>
          <Button size="s" tone="ghost" icon="x" tip={t("common.close")} onClick={() => setSeen((s) => new Set(s).add(task()!.id))} />
        </section>
      )}
    </Show>
  );
}
