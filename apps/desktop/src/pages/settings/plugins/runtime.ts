// What active plugins do outside their panels: commands in the palette and text for the clipboard.
// `usePluginRuntime()` belongs in the shell, so that it works on every page. A second call while
// the first one lives does nothing.
import { onCleanup } from "solid-js";
import { copyText } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { useEvent } from "../../../lib/query";
import { useCommands } from "../../../shell/CommandPalette";
import { toast } from "../../../ui/kit";
import { runCommand } from "./command";
import { pluginIcon, usePlugins } from "./PanelHost";

let owner: symbol | undefined;

export function usePluginRuntime() {
  if (owner) return;
  const me = (owner = Symbol());
  onCleanup(() => owner === me && (owner = undefined));

  const list = usePlugins();
  useCommands(() =>
    (list() ?? []).flatMap((c) =>
      (c.contributes.commands ?? []).map((x) => ({
        id: `plugin:${c.plugin}:${x.id}`,
        title: x.title,
        words: `${c.name} ${x.description ?? ""}`,
        group: t("plugins.title"),
        icon: pluginIcon(x.icon),
        hint: c.name,
        run: () => runCommand(c.plugin, x.id, x.title),
      })),
    ),
  );
  useEvent((e) => {
    if (e.type !== "custom" || e.topic !== "plugin.clipboard") return;
    const p = e.payload as { plugin: string; text: string };
    const name = list()?.find((c) => c.plugin === p.plugin)?.name ?? p.plugin;
    copyText(p.text).then(
      () => toast({ tone: "info", title: t("plugins.copied", { name }) }),
      // The window has to be in front for this. The user can still take the text by hand.
      () => toast({ tone: "info", title: t("plugins.wantsCopy", { name }), action: { label: t("common.copy"), run: () => copyText(p.text) } }),
    );
  });
}
