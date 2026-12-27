// Messages of the core and of plugins, such as "playing offline" or "another loader version is used".
import { callRaw } from "../api/client";
import { tx } from "../lib/i18n";
import { useEvent } from "../lib/query";
import { toast, toastError } from "../ui/kit";
import { runCommand } from "../pages/settings/plugins/command";

export function useNotices() {
  useEvent((e) => {
    if (e.type !== "notice") return;
    const { level, action } = e;
    toast({
      tone: level === "error" || level === "fatal" ? "danger" : level === "warn" ? "warn" : "info",
      title: tx(e.title),
      body: e.body ? tx(e.body) : undefined,
      // Nobody asked for these, so they stay long enough to be noticed.
      ms: 9000,
      action: action
        ? {
            label: tx(action.label),
            run: () => {
              const p = action.params as { id: string; command: string };
              return action.method === "plugins.runCommand" ? runCommand(p.id, p.command, tx(e.title)) : callRaw(action.method, action.params).catch(toastError);
            },
          }
        : undefined,
    });
  });
}
