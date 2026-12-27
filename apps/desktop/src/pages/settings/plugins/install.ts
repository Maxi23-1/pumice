// From "I want this plugin" to a plugin that runs with exactly what the user allowed.
import { createSignal } from "solid-js";
import { call } from "../../../api/client";
import type { PluginInfo, PluginInspectParams, PluginInspection } from "../../../api/types";
import { pickFile, pickFolder } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { prompt, toast } from "../../../ui/kit";
import type { Ask } from "./PermissionDialog";

const [asking, setAsking] = createSignal<Ask>();
export { asking };
export const stopAsking = () => setAsking();

/** Look at a plugin, then ask. Nothing is installed before the answer. */
export async function propose(from: PluginInspectParams, folder?: string) {
  const i: PluginInspection = await call("plugins.inspect", from);
  const m = i.manifest;
  const ids = i.permissions.map((p) => p.id);
  setAsking({
    kind: i.installed ? "update" : "install",
    name: m.name,
    author: m.author ?? "",
    version: m.version,
    from: i.installed && i.installed !== m.version ? i.installed : undefined,
    description: m.description,
    homepage: m.homepage,
    permissions: i.permissions,
    signature: i.signature,
    folder: !!folder,
    warnings: i.warnings,
    // A plugin that runs from a folder starts at once with everything it asked for.
    allOrNothing: !!folder && (m.activation ?? []).includes("onStartup"),
    accept: async (refused) => {
      const info = folder ? await call("plugins.devLink", { path: folder, approve: ids }) : await call("plugins.install", { sha256: i.sha256, approve: ids.filter((x) => !refused.includes(x)), refuse: refused });
      if (folder && refused.length) await call("plugins.permissions", { id: info.id, revoke: refused });
      toast({ tone: "ok", title: t("plugins.ready", { name: m.name }) });
    },
  });
}

/** Ask about what a plugin still waits for, after an update that wants more. */
export async function review(p: PluginInfo) {
  const { permissions } = await call("plugins.permissions", { id: p.id });
  setAsking({
    kind: "more",
    name: p.name,
    author: p.author,
    version: p.version,
    homepage: p.homepage,
    icon: p.icon,
    permissions: permissions.filter((x) => p.missing.includes(x.id)),
    signature: p.signature,
    folder: !!p.dev,
    accept: async (refused) => {
      await call("plugins.approve", { id: p.id, approve: p.missing.filter((x) => !refused.includes(x)), refuse: refused });
      await call("plugins.enable", { id: p.id });
    },
  });
}

export async function fromFile() {
  const path = await pickFile({ title: t("plugins.pickFile"), extensions: ["pumiceplugin", "zip"] });
  if (path) await propose({ path });
}

export async function fromLink() {
  const url = await prompt({
    title: t("plugins.fromLink"),
    label: t("plugins.linkLabel"),
    placeholder: "https://",
    confirm: t("common.next"),
    validate: (v) => (/^https:\/\/\S+\.\S+/.test(v.trim()) ? undefined : t("plugins.linkBad")),
  });
  if (url) await propose({ url });
}

export async function fromFolder() {
  const path = await pickFolder(t("plugins.pickFolder"));
  if (path) await propose({ path }, path);
}
