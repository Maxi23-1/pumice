// Accounts list and sign-in, shared by onboarding and settings.
import { createSignal, For, onCleanup, Show } from "solid-js";
import { callRaw } from "../api/client";
import type { TaskInfo, Text } from "../api/types";
import { copyText, openExternal } from "../lib/files";
import { t, tx } from "../lib/i18n";
import { useRaw } from "../lib/query";
import { appSettings, waitTask } from "../lib/state";
import { Head } from "../ui/art";
import { Badge, Button, Callout, Checkbox, confirm, Dialog, Icon, MenuButton, type Status, TextField, toast, toastError } from "../ui/kit";
import { declareOwnership } from "./actions";
import type { Account } from "./SidePanel";

interface AccountRow extends Account {
  reason?: Text | null;
}
interface SignInStatus {
  microsoftConfigured: boolean;
  offlineAllowed: boolean;
  offlineReason?: Text | null;
}
interface Login {
  loginId: string;
  url: string;
  userCode?: string | null;
  expiresAt: number;
  task?: TaskInfo;
}

export function AccountsPanel(props: { compact?: boolean }) {
  const list = useRaw<AccountRow[]>("accounts.list", () => ({}), { on: ["accountsChanged", "settingsChanged"] });
  const status = useRaw<SignInStatus>("accounts.status", () => ({}), { on: ["accountsChanged", "settingsChanged"] });
  const [offline, setOffline] = createSignal(false);
  const [login, setLogin] = createSignal<Login>();

  const signIn = async (flow: "browser" | "device") => {
    const l = (await callRaw("accounts.login", { flow })) as Login;
    setLogin(l);
    if (flow === "browser") await openExternal(l.url);
    if (l.task)
      waitTask(l.task)
        .then(() => toast({ tone: "ok", title: t("accounts.added") }))
        .catch(toastError)
        .finally(() => setLogin());
  };
  const cancel = () => {
    const l = login();
    setLogin();
    if (l) void callRaw("accounts.loginCancel", { loginId: l.loginId }).catch(() => {});
  };
  onCleanup(cancel);

  const tone = (s: string): Status => (s === "ok" ? "ok" : s === "offline" ? "info" : s === "expiring" ? "warn" : "danger");
  const removeAccount = async (a: AccountRow) => {
    if (await confirm({ title: t("accounts.removeTitle", { name: a.name }), body: t("accounts.removeBody"), confirm: t("common.remove"), tone: "danger" })) await callRaw("accounts.remove", { id: a.id });
  };

  return (
    <div class="col gap-l" data-secure>
      <Show when={list()?.length}>
        <div class="list">
          <For each={list()}>
            {(a) => (
              <div class="list-row">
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
                  <Button size="s" onClick={() => callRaw("accounts.setActive", { id: a.id })}>
                    {t("accounts.use")}
                  </Button>
                </Show>
                <MenuButton
                  tone="ghost"
                  size="s"
                  icon="ellipsis-vertical"
                  tip={t("common.more")}
                  items={() => [
                    a.kind === "microsoft" && { label: t("common.refresh"), icon: "refresh-cw" as const, onSelect: () => callRaw("accounts.refresh", { id: a.id }) },
                    { label: t("common.remove"), icon: "trash-2" as const, tone: "danger" as const, onSelect: () => removeAccount(a) },
                  ]}
                />
              </div>
            )}
          </For>
        </div>
      </Show>

      <Show when={status() && !status()!.microsoftConfigured}>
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
        <Button tone="primary" size={props.compact ? "l" : "m"} icon="log-in" disabled={!status()?.microsoftConfigured} onClick={() => signIn("browser")}>
          {t("accounts.signIn")}
        </Button>
        <Show when={status()?.microsoftConfigured}>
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

function OfflineDialog(props: { open: boolean; status?: SignInStatus; onClose: () => void }) {
  const [name, setName] = createSignal("");
  const [owns, setOwns] = createSignal(false);
  const valid = () => /^[A-Za-z0-9_]{3,16}$/.test(name());
  const mustDeclare = () => !props.status?.microsoftConfigured && !appSettings()?.ownsGame;
  const blocked = () => props.status?.microsoftConfigured && !props.status.offlineAllowed;
  const add = async () => {
    if (mustDeclare()) await declareOwnership();
    await callRaw("accounts.addOffline", { name: name() });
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
