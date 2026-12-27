// Ways to let friends in, for a server or for a world that is open in the game. Nothing is sent to
// anybody before the user read what is sent and said yes.
import { createMemo, createSignal, For, Match, Show, Switch } from "solid-js";
import { ApiError, call } from "../../../api/client";
import type { ServerView, StartTunnelParams, Text, TunnelOption, TunnelStatus, TunnelTarget, TunnelTest } from "../../../api/types";
import { copyText, openExternal } from "../../../lib/files";
import { bytes, num, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { activeTasks } from "../../../lib/state";
import { Badge, Button, Callout, confirm, Dialog, ErrorNote, errorText, Icon, type IconName, MenuButton, Skeleton, Spinner, TextField, toast, toastError } from "../../../ui/kit";
import { openDialog } from "../../worlds/shared";
import { asError, copyAddress, done, forgetTunnel, isActive, isRunning, needs, startServer, playersNeed, tunnelOf } from "./shared";

const ICON: Record<TunnelOption["kind"], IconName> = { lan: "house", direct: "plug", playit: "gamepad-2", bore: "waypoints", e4mc: "puzzle", essential: "users-round", tailscale: "network", radmin: "monitor" };
/** The question before this one closes first. Otherwise it would take the keyboard along when it goes. */
const after = (body: Parameters<typeof openDialog>[0]) => void setTimeout(() => openDialog(body), 60);
type Extra = Pick<StartTunnelParams, "relay" | "relayPassword">;

export default function Friends(props: { target: TunnelTarget; server?: ServerView }) {
  const options = useQuery("tunnels.options", () => props.target);
  const tunnel = () => tunnelOf(props.target);
  const open = () => tunnel() && tunnel()!.phase !== "failed";
  const ready = () => !props.server || isRunning(props.server);
  const lan = () => options()?.find((o) => o.kind === "lan");
  const ways = createMemo(() => (options() ?? []).filter((o) => o.canStart));
  /** What the big button uses. The core goes on to another relay by itself when this one is down. */
  const easy = () => ways().find((o) => o.kind === "e4mc");
  const others = () => ways().filter((o) => o !== easy());
  const links = () => (options() ?? []).filter((o) => !o.canStart && o.url);

  const begin = async (o: TunnelOption, extra: Extra = {}) => {
    const kind = o === easy() ? undefined : o.kind;
    const go = async (more: Partial<StartTunnelParams>) => {
      const info = await call("tunnels.start", { ...props.target, kind, ...extra, ...more });
      // How it goes is told by the state of the tunnel, shown at the top of this page.
      void done(info).catch((e) => {
        if (!tunnelOf(props.target)?.error) toastError(e);
      });
      void options.refetch();
    };
    const attempt = async (more: Partial<StartTunnelParams>) => {
      try {
        await go(more);
      } catch (e) {
        const text = e instanceof ApiError ? (e.details as { text?: Text } | null)?.text : undefined;
        if (needs(e) === "consent") return void ask(text ?? o.consent, more);
        if (needs(e) === "acceptRisk") return void after((close) => <RiskDialog text={text} server={props.server!} close={close} onSafe={() => attempt(more)} onRisk={() => attempt({ ...more, acceptRisk: true })} />);
        throw e;
      }
    };
    const ask = (text: Text | null | undefined, more: Partial<StartTunnelParams>) => after((close) => <ConsentDialog option={o} text={text} close={close} onYes={() => attempt({ ...more, consent: true })} />);
    // A relay of one's own has its own text, which only the core knows.
    if (!o.consented && !extra.relay) return ask(o.consent, {});
    await attempt({});
  };
  const forget = async (o: TunnelOption) => {
    if (!(await confirm({ title: t("hosting.forgetTitle", { name: o.name }), body: t("hosting.forgetBody"), confirm: t("hosting.forget") }))) return;
    await call("tunnels.forget", { kind: o.kind });
    await options.refetch();
  };

  return (
    <div class="hst-stack" data-part="hosting-friends">
      <Show when={tunnel()}>{(x) => <TunnelCard tunnel={x()} target={props.target} server={props.server} onRetry={() => begin(ways().find((o) => o.kind === x().kind) ?? easy()!)} />}</Show>
      <Show when={!ready()}>
        <Callout
          tone="info"
          icon="power"
          title={t(props.server && isActive(props.server) ? "hosting.waitStart" : "hosting.startFirst")}
          actions={
            <Show when={props.server && !isActive(props.server) && props.server.status.phase !== "not_installed"}>
              <Button size="s" tone="primary" icon="power" onClick={() => startServer(props.server!)}>
                {t("hosting.start")}
              </Button>
            </Show>
          }
        >
          {t("hosting.startFirstBody")}
        </Callout>
      </Show>
      <Show when={options.error()}>{(e) => <ErrorNote error={e()} retry={options.refetch} />}</Show>
      <Show
        when={options()}
        fallback={
          <Show when={!options.error()}>
            <p class="row gap-s muted">
              <Spinner size={16} />
              {t("hosting.looking")}
            </p>
            <Skeleton h="86px" r="var(--p-radius-l)" />
            <Skeleton h="210px" r="var(--p-radius-l)" />
          </Show>
        }
      >
        <Show when={lan()}>
          {(o) => (
            <section class="hst-group">
              <h2>{t("hosting.sameHouse")}</h2>
              <div class="card hst-way" data-flat>
                <span class="hst-round">
                  <Icon name="house" />
                </span>
                <div class="grow">
                  <p>{tx(o().about)}</p>
                  <p class="muted">{o().available === "yes" ? tx(o().cons[0]) : tx(o().reason)}</p>
                </div>
                <Show when={o().address && ready()}>
                  <Address value={o().address!} />
                </Show>
              </div>
            </section>
          )}
        </Show>
        <Show when={!open()}>
          <section class="hst-group">
            <h2>{t("hosting.overInternet")}</h2>
            <Show when={easy()}>
              {(o) => (
                <div class="card hst-invite" data-part="hosting-invite">
                  <Icon name="users-round" size={34} />
                  <div class="grow">
                    <h3>{t("hosting.inviteTitle")}</h3>
                    <p>{t("hosting.inviteBody")}</p>
                    <p class="muted">{tx(o().cons[0])}</p>
                  </div>
                  <Button tone="primary" size="l" icon="globe" disabled={!ready()} onClick={() => begin(o())}>
                    {t("hosting.invite")}
                  </Button>
                  <Show when={o().consented}>
                    <MenuButton size="s" tone="ghost" icon="ellipsis" tip={t("common.more")} items={() => [{ label: t("hosting.forget"), icon: "eraser", onSelect: () => forget(o()) }]} />
                  </Show>
                </div>
              )}
            </Show>
          </section>
          <details class="hst-fold">
            <summary>{t("hosting.otherWays")}</summary>
            <div class="col">
              <For each={others()}>{(o) => <Way option={o} ready={ready()} onStart={(x) => begin(o, x)} onForget={() => forget(o)} />}</For>
            </div>
            <h3>{t("hosting.otherTools")}</h3>
            <p class="muted">{t("hosting.otherToolsHint")}</p>
            <div class="hst-tools-grid">
              <For each={links()}>
                {(o) => (
                  <article class="card hst-tool">
                    <div class="row">
                      <Icon name={ICON[o.kind]} size={22} />
                      <b class="grow truncate">{o.name}</b>
                      <Show when={o.needsAccount}>
                        <Badge>{t("hosting.account")}</Badge>
                      </Show>
                    </div>
                    <p>{tx(o.about)}</p>
                    <Points option={o} />
                    <Button size="s" iconEnd="external-link" onClick={() => openExternal(o.url!)}>
                      {t("hosting.website")}
                    </Button>
                  </article>
                )}
              </For>
            </div>
          </details>
        </Show>
      </Show>
    </div>
  );
}

function Points(props: { option: TunnelOption }) {
  return (
    <ul class="hst-points">
      <For each={props.option.pros}>
        {(x) => (
          <li data-good="">
            <Icon name="check" size={15} />
            {tx(x)}
          </li>
        )}
      </For>
      <For each={props.option.cons}>
        {(x) => (
          <li>
            <Icon name="minus" size={15} />
            {tx(x)}
          </li>
        )}
      </For>
      <Show when={props.option.thirdParty}>
        <li>
          <Icon name="eye" size={15} />
          {tx(props.option.thirdParty)}
        </li>
      </Show>
    </ul>
  );
}

function Way(props: { option: TunnelOption; ready: boolean; onStart: (extra?: Extra) => Promise<unknown>; onForget: () => unknown }) {
  const o = () => props.option;
  const [open, setOpen] = createSignal(false);
  const [own, setOwn] = createSignal(false);
  const [relay, setRelay] = createSignal("");
  const [password, setPassword] = createSignal("");
  const no = () => o().available === "no";
  const start = () => (own() && relay().trim() ? props.onStart({ relay: relay().trim(), relayPassword: password() }) : props.onStart());
  return (
    <article class="card hst-way" data-no={no() ? "" : undefined} data-part="hosting-way">
      <span class="hst-round">
        <Icon name={ICON[o().kind]} />
      </span>
      <div class="grow">
        <div class="row wrap gap-s">
          <h3>{t(`hosting.way_${o().kind}`)}</h3>
          <Show when={no()}>
            <Badge tone="warn">{t("hosting.notHere")}</Badge>
          </Show>
          <Show when={o().needsAccount}>
            <Badge>{t("hosting.account")}</Badge>
          </Show>
        </div>
        <p>{tx(o().about)}</p>
        <Show when={o().reason}>
          <p class={no() ? "hst-warn" : "muted"}>{tx(o().reason)}</p>
        </Show>
        <Show when={open()}>
          <Points option={o()} />
          <Show when={o().kind === "bore"}>
            <Show
              when={own()}
              fallback={
                <Button size="s" tone="ghost" icon="server-cog" onClick={() => void setOwn(true)}>
                  {t("hosting.ownRelay")}
                </Button>
              }
            >
              <div class="hst-two">
                <label class="label">
                  <span>{t("hosting.relay")}</span>
                  <TextField value={relay()} onInput={setRelay} placeholder="bore.example.com" />
                </label>
                <label class="label">
                  <span>{t("hosting.relayPassword")}</span>
                  <TextField type="password" value={password()} onInput={setPassword} autocomplete="new-password" />
                </label>
              </div>
            </Show>
          </Show>
        </Show>
      </div>
      <div class="hst-way-act">
        <Button icon="globe" disabled={!props.ready || no()} onClick={start}>
          {t("hosting.openUp")}
        </Button>
        <div class="row gap-s">
          <Button size="s" tone="ghost" iconEnd={open() ? "chevron-up" : "chevron-down"} aria-expanded={open()} onClick={() => void setOpen(!open())}>
            {t(open() ? "common.hide" : "common.details")}
          </Button>
          <Show when={o().consented || o().url}>
            <MenuButton
              size="s"
              tone="ghost"
              icon="ellipsis"
              tip={t("common.more")}
              items={() => [
                !!o().url && { label: t("hosting.website"), icon: "external-link", onSelect: () => openExternal(o().url!) },
                o().consented && { label: t("hosting.forget"), icon: "eraser", onSelect: props.onForget },
              ]}
            />
          </Show>
        </div>
      </div>
    </article>
  );
}

function Address(props: { value: string; big?: boolean }) {
  return (
    <div class="hst-address" data-big={props.big ? "" : undefined}>
      <b class="selectable mono" style={props.big ? { "font-size": "var(--p-text-2xl)" } : undefined}>
        {props.value}
      </b>
      <Button tone={props.big ? "primary" : "soft"} icon="copy" onClick={() => copyAddress(props.value)}>
        {t("common.copy")}
      </Button>
    </div>
  );
}

/** An open tunnel: the address, whether it works, and the way to close it. */
export function TunnelCard(props: { tunnel: TunnelStatus; target: TunnelTarget; server?: ServerView; onRetry?: () => Promise<unknown> }) {
  const x = () => props.tunnel;
  const [test, setTest] = createSignal<TunnelTest>();
  const online = () => x().phase === "online";
  const step = () => activeTasks().find((k) => k.kind === "tunnels.start" && (props.target.server ? k.subject === props.target.server : !k.subject));
  const close = async () => {
    if (x().phase !== "failed") await call("tunnels.stop", props.target);
    forgetTunnel(props.target);
    setTest();
  };
  const invitation = async () => {
    await copyText(props.server ? t("hosting.invitation", { name: props.server.name, address: x().address!, version: playersNeed(props.server) }) : t("hosting.invitationWorld", { address: x().address! }));
    toast({ tone: "ok", title: t("hosting.invitationCopied") });
  };
  const way = () => t(`hosting.way_${x().kind}`);
  const problem = () => (x().error ? errorText(asError(x().error)) : undefined);
  return (
    <section class="hst-tunnel" data-part="hosting-tunnel" data-phase={x().phase} aria-live="polite">
      <Switch>
        <Match when={online() || x().phase === "reconnecting"}>
          <div class="row between">
            <h2>
              <span class="dot" data-tone={online() ? "ok" : "warn"} data-live="" />
              {t(online() ? "hosting.tunnelOpen" : "hosting.tunnelLost")}
            </h2>
            <span class="muted num">
              {way()}
              <Show when={online() && x().latencyMs != null}> · {t("hosting.delay", { ms: num(x().latencyMs!) })}</Show>
            </span>
          </div>
          <Show when={x().address}>
            {(a) => (
              <>
                <Address big value={a()} />
                <p class="soft">{t("hosting.tellFriends")}</p>
              </>
            )}
          </Show>
          <Show when={x().note}>
            <p class="muted">{tx(x().note)}</p>
          </Show>
          <Show when={test()}>
            {(r) => (
              <Callout tone={r().reachable ? "ok" : "warn"} title={t(r().reachable ? "hosting.testGood" : "hosting.testBad")}>
                {tx(r().explanation)} {r().latencyMs != null ? t("hosting.testDelay", { ms: num(r().latencyMs!) }) : ""}
              </Callout>
            )}
          </Show>
          <div class="row wrap">
            <Button icon="check-check" disabled={!x().address} onClick={async () => void setTest(await call("tunnels.test", props.target))}>
              {t("hosting.test")}
            </Button>
            <Button icon="message-square" disabled={!x().address} onClick={invitation}>
              {t("hosting.copyInvitation")}
            </Button>
            <span class="grow" />
            <Show when={x().sent != null && x().received != null}>
              <span class="muted num">{t("hosting.traffic", { count: x().connections ?? 0, size: bytes(x().sent! + x().received!) })}</span>
            </Show>
            <Button tone="danger" icon="x" onClick={close}>
              {t("common.close")}
            </Button>
          </div>
        </Match>
        <Match when={x().phase === "waiting_for_user"}>
          <h2>
            <Icon name="mouse-pointer-click" />
            {t("hosting.yourTurn")}
          </h2>
          <p class="soft">{tx(x().note) || t("hosting.yourTurnBody")}</p>
          <div class="row wrap">
            <Show when={x().action}>
              {(a) => (
                <Button tone="primary" size="l" iconEnd="external-link" onClick={() => openExternal(a().url)}>
                  {tx(a().label)}
                </Button>
              )}
            </Show>
            <Button onClick={close}>{t("common.cancel")}</Button>
          </div>
        </Match>
        <Match when={x().phase === "failed"}>
          <h2>
            <Icon name="circle-x" />
            {problem()?.title ?? t("hosting.tunnelFailed")}
          </h2>
          <Show when={problem()?.hint}>
            <p class="soft">{problem()!.hint}</p>
          </Show>
          <div class="row wrap">
            <Show when={props.onRetry}>
              <Button tone="primary" icon="rotate-cw" onClick={() => props.onRetry!()}>
                {t("common.retry")}
              </Button>
            </Show>
            <Button onClick={close}>{t("common.close")}</Button>
          </div>
        </Match>
        <Match when={true}>
          <h2>
            <Spinner />
            {t("hosting.opening", { way: way() })}
          </h2>
          <p class="soft">{tx(step()?.stage) || t("hosting.openingBody")}</p>
          <div class="row">
            <Button onClick={close}>{t("common.cancel")}</Button>
          </div>
        </Match>
      </Switch>
    </section>
  );
}

function ConsentDialog(props: { option: TunnelOption; text: Text | null | undefined; close: () => void; onYes: () => Promise<unknown> }) {
  const o = props.option;
  return (
    <Dialog
      open
      secure
      width={540}
      title={o.kind === "e4mc" ? t("hosting.inviteFriendsQ") : t("hosting.consentTitle", { way: t(`hosting.way_${o.kind}`) })}
      onClose={props.close}
      footer={
        <>
          <Button onClick={props.close}>{t("hosting.consentNo")}</Button>
          <Button
            tone="primary"
            icon="globe"
            onClick={async () => {
              await props.onYes();
              props.close();
            }}
          >
            {t("hosting.consentYes")}
          </Button>
        </>
      }
    >
      <div class="col">
        <h3 class="hst-consent-head">
          <Icon name="eye" />
          {t("hosting.consentWhat")}
        </h3>
        <p>{tx(props.text)}</p>
        <p class="muted">{t("hosting.consentAnyone")}</p>
        <Show when={o.url}>
          <Button size="s" iconEnd="external-link" style={{ "align-self": "flex-start" }} onClick={() => openExternal(o.url!)}>
            {t("hosting.websiteOf", { name: o.name })}
          </Button>
        </Show>
      </div>
    </Dialog>
  );
}

function RiskDialog(props: { text: Text | undefined; server: ServerView; close: () => void; onSafe: () => Promise<unknown>; onRisk: () => Promise<unknown> }) {
  return (
    <Dialog
      open
      secure
      width={540}
      title={t("hosting.openTitle")}
      onClose={props.close}
      footer={
        <>
          <Button
            tone="danger"
            onClick={async () => {
              await props.onRisk();
              props.close();
            }}
          >
            {t("hosting.riskYes")}
          </Button>
          <Button
            tone="primary"
            icon="shield-check"
            onClick={async () => {
              await call("hosting.whitelist", { server: props.server.id, enabled: true });
              await props.onSafe();
              props.close();
            }}
          >
            {t("hosting.riskSafe")}
          </Button>
        </>
      }
    >
      <p>{tx(props.text)}</p>
    </Dialog>
  );
}
