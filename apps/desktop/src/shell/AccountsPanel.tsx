// Accounts list and sign-in, shared by onboarding and settings.
import { createSignal, For, onCleanup, Show } from "solid-js";
import { call } from "../api/client";
import type { AccountInfo, AccountsStatus, LoginStart } from "../api/types";
import { copyText, openExternal } from "../lib/files";
import { t, tx } from "../lib/i18n";
import { useQuery } from "../lib/query";
import { appSettings, waitTask } from "../lib/state";
import { Head } from "../ui/art";
import { Badge, Button, Callout, Checkbox, confirm, Dialog, Icon, MenuButton, type MenuEntry, openMenu, type Status, TextField, toast, toastError } from "../ui/kit";
import { declareOwnership } from "./actions";

export function AccountsPanel(props: { compact?: boolean }) {
  const list = useQuery("accounts.list", () => ({}), { on: ["accountsChanged", "settingsChanged"] });
  const status = useQuery("accounts.status", () => ({}), { on: ["accountsChanged", "settingsChanged"] });
  const [offline, setOffline] = createSignal(false);
  const [login, setLogin] = createSignal<LoginStart>();

  const signIn = async (flow: "browser" | "device") => {
    const l = await call("accounts.login", { flow });
    setLogin(l);
    if (flow === "browser" && !l.browserOpened) await openExternal(l.url);
    // The id of the sign-in is also the id of the task that waits for it.
    call("tasks.get", { id: l.loginId })
      .then(waitTask)
      .then(() => toast({ tone: "ok", title: t("accounts.added") }))
      .catch((e) => e?.code !== "cancelled" && toastError(e))
      .finally(() => setLogin());
  };
  const cancel = () => {
    const l = login();
    setLogin();
    if (l) void call("accounts.loginCancel", { loginId: l.loginId }).catch(() => {});
  };
  onCleanup(cancel);

  const tone = (s: string): Status => (s === "ok" ? "ok" : s === "offline" ? "info" : s === "expiring" ? "warn" : "danger");
  const removeAccount = async (a: AccountInfo) => {
    if (await confirm({ title: t("accounts.removeTitle", { name: a.name }), body: t("accounts.removeBody"), confirm: t("common.remove"), tone: "danger" })) await call("accounts.remove", { account: a.id });
  };

  const menu = (a: AccountInfo): MenuEntry[] => [
    !a.active && { label: t("accounts.use"), icon: "check", onSelect: () => call("accounts.setActive", { account: a.id }) },
    a.kind === "microsoft" && { label: t("common.refresh"), icon: "refresh-cw", onSelect: () => call("accounts.refresh", { account: a.id }) },
    { label: t("common.remove"), icon: "trash-2", tone: "danger", onSelect: () => removeAccount(a) },
  ];

  return (
    <div class="col gap-l" data-secure>
      <Show when={list()?.length}>
        <div class="list">
          <For each={list()}>
            {(a) => (
              <div class="list-row" onContextMenu={(e) => openMenu(e, menu(a))}>
                <Head account={a.id} size={40} />
                <div class="grow">
                  <b>{a.name}</b>
                  <div class="muted" style={{ "font-size": "var(--p-text-s)" }}>
                    {a.kind === "microsoft" ? "Microsoft" : t("accounts.offlineAccount")}
                    <Show when={a.reason}> · {tx(a.reason)}</Show>
                  </div>
                </div>
                <Badge tone={tone(a.status)}>{t(`accounts.status_${a.status}`)}</Badge>
                <Show when={!a.active} fallback={<Badge tone="accent" icon="check">{t("accounts.active")}</Badge>}>
                  <Button size="s" onClick={() => call("accounts.setActive", { account: a.id })}>
                    {t("accounts.use")}
                  </Button>
                </Show>
                <MenuButton
                  tone="ghost"
                  size="s"
                  icon="ellipsis-vertical"
                  tip={t("common.more")}
                  items={() => menu(a)}
                />
              </div>
            )}
          </For>
        </div>
      </Show>

      <Show when={status() && !status()!.signInAvailable}>
        <Callout
          tone="info"
          title={t("accounts.notConfigured")}
          actions={
            <Button size="s" icon="external-link" onClick={() => openExternal("https://github.com/Maxi23-1/pumice/blob/main/docs/microsoft-login.md")}>
              {t("common.learnMore")}
            </Button>
          }
        >
          {t("accounts.notConfiguredBody")}
        </Callout>
      </Show>

      <div class="row wrap">
        <Button tone="primary" size={props.compact ? "l" : "m"} icon="log-in" disabled={!status()?.signInAvailable} onClick={() => signIn("browser")}>
          {t("accounts.signIn")}
        </Button>
        <Show when={status()?.signInAvailable}>
          <Button tone="ghost" icon="qr-code" onClick={() => signIn("device")}>
            {t("accounts.withCode")}
          </Button>
        </Show>
        <Button size={props.compact ? "l" : "m"} icon="user-plus" onClick={() => void setOffline(true)}>
          {t("accounts.addOffline")}
        </Button>
      </div>

      <OfflineDialog open={offline()} status={status()} onClose={() => setOffline(false)} />
      <Dialog open={!!login()} secure width={440} title={t("accounts.waiting")} onClose={cancel}>
        <div class="col" style={{ "text-align": "center", "align-items": "center", padding: "10px 0" }}>
          <Show
            when={login()?.userCode}
            fallback={
              <>
                <Icon name="loader-circle" spin size={30} />
                <p class="soft">{t("accounts.browserHint")}</p>
              </>
            }
          >
            <p class="soft">{t("accounts.codeHint")}</p>
            <button type="button" class="mono selectable" style={{ "font-size": "2rem", "font-weight": 700, "letter-spacing": ".12em" }} onClick={() => copyText(login()!.userCode!)}>
              {login()!.userCode}
            </button>
          </Show>
          <Button icon="external-link" onClick={() => openExternal(login()!.url)}>
            {t("accounts.openPage")}
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

function OfflineDialog(props: { open: boolean; status?: AccountsStatus; onClose: () => void }) {
  const [name, setName] = createSignal("");
  const [owns, setOwns] = createSignal(false);
  const valid = () => /^[A-Za-z0-9_]{3,16}$/.test(name());
  const mustDeclare = () => !props.status?.signInAvailable && !appSettings()?.ownsGame;
  const blocked = () => props.status?.signInAvailable && !props.status.offlineAllowed;
  const add = async () => {
    if (mustDeclare()) await declareOwnership();
    await call("accounts.addOffline", { name: name() });
    setName("");
    props.onClose();
  };
  return (
    <Dialog
      open={props.open}
      secure
      width={460}
      title={t("accounts.addOffline")}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" disabled={!valid() || blocked() || (mustDeclare() && !owns())} onClick={add}>
            {t("common.add")}
          </Button>
        </>
      }
    >
      <div class="col">
        <Show when={!blocked()} fallback={<Callout tone="warn">{tx(props.status?.offlineReason)}</Callout>}>
          <p class="soft">{t("accounts.offlineBody")}</p>
          <label class="label">
            <span>{t("accounts.playerName")}</span>
            <TextField value={name()} onInput={setName} maxLength={16} placeholder="Steve_42" invalid={!!name() && !valid()} autofocus />
            <span class="hint">{t("accounts.nameRules")}</span>
          </label>
          <Show when={mustDeclare()}>
            <button type="button" class="row" onClick={() => setOwns(!owns())}>
              <Checkbox checked={owns()} onChange={setOwns} label={t("accounts.iOwn")} />
              <span>{t("accounts.iOwn")}</span>
            </button>
          </Show>
        </Show>
      </div>
    </Dialog>
  );
}
