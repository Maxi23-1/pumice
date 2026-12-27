// The question before a plugin may run. It is a secure dialog: themes cannot restyle it and
// plugins cannot reach it.
import { createSignal, For, type JSX, Show } from "solid-js";
import { assetUrl } from "../../../api/client";
import type { FileIssue, PluginPermissionItem, PluginSignature } from "../../../api/types";
import { t, tx } from "../../../lib/i18n";
import { Button, Callout, Dialog, Icon, type IconName, Switch } from "../../../ui/kit";
import "./plugins.css";

export interface Ask {
  kind: "install" | "update" | "more";
  name: string;
  author: string;
  version: string;
  from?: string;
  description?: string;
  homepage?: string;
  icon?: string | null;
  permissions: PluginPermissionItem[];
  signature: PluginSignature;
  /** Runs from a folder of this computer. */
  folder?: boolean;
  warnings?: FileIssue[];
  /** The plugin starts by itself, so single permissions can only be taken back afterwards. */
  allOrNothing?: boolean;
  accept: (refused: string[]) => Promise<unknown>;
}

const RISKS = ["high", "medium", "low"] as const;

const iconOf = (id: string): IconName => {
  if (id.startsWith("net:")) return "globe";
  if (id.startsWith("fs:")) return "folder";
  if (id.includes("account")) return "users";
  if (id === "notifications") return "bell";
  if (id === "clipboard") return "clipboard";
  const area = id.split(":")[1] ?? "";
  return ({ instances: "box", worlds: "globe", servers: "server", screenshots: "image", settings: "settings-2", themes: "palette", game: "play", content: "package", hosting: "server-cog", basic: "info" } as Record<string, IconName>)[area] ?? "key-round";
};

export const PluginIcon = (props: { icon?: string | null; size?: number }) => (
  <span class="pl-icon" style={{ width: `${props.size ?? 44}px`, height: `${props.size ?? 44}px` }}>
    <Show when={props.icon} fallback={<Icon name="puzzle" size={(props.size ?? 44) * 0.5} />}>
      {(s) => <img src={assetUrl(s())} alt="" />}
    </Show>
  </span>
);

/** Permissions grouped by how much could go wrong, worst first. */
export function PermissionList(props: { items: PluginPermissionItem[]; control: (p: PluginPermissionItem) => JSX.Element }) {
  return (
    <For each={RISKS}>
      {(risk) => (
        <Show when={props.items.some((p) => p.risk === risk)}>
          <section class="pl-risk" data-risk={risk}>
            <h3>
              <Icon name={risk === "high" ? "shield-alert" : risk === "medium" ? "shield" : "shield-check"} size={16} />
              {t(`plugins.risk_${risk}`)}
            </h3>
            <div class="list">
              <For each={props.items.filter((p) => p.risk === risk)}>
                {(p) => (
                  <div class="list-row pl-perm">
                    <Icon name={iconOf(p.id)} />
                    <span class="grow selectable">{tx(p.title)}</span>
                    {props.control(p)}
                  </div>
                )}
              </For>
            </div>
          </section>
        </Show>
      )}
    </For>
  );
}

export function PermissionDialog(props: { ask: Ask; onClose: () => void }) {
  const a = props.ask;
  const [off, setOff] = createSignal<string[]>([]);
  const toggle = (id: string, on: boolean) => setOff((l) => (on ? l.filter((x) => x !== id) : [...l, id]));
  const trust = (): { tone: "ok" | "info" | "warn"; icon: IconName; key: string } =>
    a.folder
      ? { tone: "info", icon: "folder", key: "folder" }
      : a.signature.state === "verified"
        ? { tone: "ok", icon: "badge-check", key: "verified" }
        : a.signature.state === "author"
          ? { tone: "info", icon: "fingerprint", key: "author" }
          : { tone: "warn", icon: "shield-alert", key: "unsigned" };
  return (
    <Dialog
      open
      secure
      width={600}
      onClose={props.onClose}
      title={t(`plugins.ask_${a.kind}`, { name: a.name })}
      footer={
        <>
          <Button autofocus onClick={props.onClose}>
            {a.kind === "install" ? t("common.cancel") : t("plugins.notNow")}
          </Button>
          <Button
            tone="primary"
            icon="check"
            onClick={async () => {
              await a.accept(off());
              props.onClose();
            }}
          >
            {off().length ? t("plugins.allowSome", { count: a.permissions.length - off().length }) : t(a.permissions.length ? (a.kind === "install" ? "plugins.allowInstall" : "plugins.allow") : a.kind === "install" ? "common.install" : "common.update")}
          </Button>
        </>
      }
    >
      <div class="col pl-ask">
        <div class="row">
          <PluginIcon icon={a.kind === "install" ? null : a.icon} size={52} />
          <div class="grow">
            <b>{a.author ? t("plugins.by", { author: a.author }) : t("plugins.noAuthor")}</b>
            <span class="muted">
              {a.from ? t("plugins.versionChange", { from: a.from, to: a.version }) : t("plugins.version", { v: a.version })}
              <Show when={a.homepage}>
                <span class="selectable"> · {a.homepage!.replace(/^https?:\/\//, "")}</span>
              </Show>
            </span>
            <Show when={a.description}>
              <span class="soft clamp-2">{a.description}</span>
            </Show>
          </div>
        </div>
        <Callout tone={trust().tone} icon={trust().icon} title={t(`plugins.trust_${trust().key}`)}>
          {t(`plugins.trustWhy_${trust().key}`)}
        </Callout>

        <Show when={a.permissions.length} fallback={<Callout tone="ok" icon="shield-check" title={t("plugins.asksNothing")} />}>
          <p class="soft">{t(a.kind === "install" ? "plugins.wants" : "plugins.wantsMore")}</p>
          <PermissionList
            items={a.permissions}
            control={(p) => (
              <Show when={!a.allOrNothing}>
                <Switch checked={!off().includes(p.id)} label={tx(p.title)} onChange={(v) => toggle(p.id, v)} />
              </Show>
            )}
          />
          <Show when={a.allOrNothing} fallback={<p class="muted">{off().length ? t("plugins.mayBreak") : t("plugins.canChoose")}</p>}>
            <p class="muted">{t("plugins.allOrNothing")}</p>
          </Show>
        </Show>

        <Show when={a.warnings?.length}>
          <Callout tone="warn" title={t("plugins.fileWarnings")}>
            <For each={a.warnings}>{(w) => <div>{w.reason}</div>}</For>
          </Callout>
        </Show>

        <section class="pl-never">
          <h3>{t("plugins.never")}</h3>
          <ul>
            <For each={["accounts", "programs", "files", "plugins"] as const}>
              {(k) => (
                <li>
                  <Icon name="ban" size={15} />
                  {t(`plugins.never_${k}`)}
                </li>
              )}
            </For>
          </ul>
        </section>
      </div>
    </Dialog>
  );
}
