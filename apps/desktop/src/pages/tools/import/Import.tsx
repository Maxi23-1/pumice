// Bring games in: from other launchers, from a file, from a code or a link. The address says
// which step is shown, so links from outside and the back button work.
import { Match, Switch } from "solid-js";
import { query } from "../../../lib/router";
import type { PackSource } from "../api";
import { Choose } from "./Choose";
import { Front } from "./Front";
import { Preview } from "./Preview";
import "./import.css";

const FIELDS = ["path", "url", "code", "provider", "project", "version"] as const;

export default function Import() {
  const source = () => {
    const q = query();
    const out: PackSource = {};
    for (const k of FIELDS) if (q.get(k)) out[k] = q.get(k)!;
    return Object.keys(out).length ? JSON.stringify(out) : undefined;
  };
  const launcher = () => query().get("from") && `${query().get("from")}\n${query().get("root") ?? ""}`;
  return (
    <Switch fallback={<Front />}>
      <Match when={source()} keyed>
        {(s) => <Preview source={JSON.parse(s) as PackSource} />}
      </Match>
      <Match when={launcher()} keyed>
        {(l) => <Choose launcher={l.split("\n")[0]!} path={l.split("\n")[1] || undefined} />}
      </Match>
    </Switch>
  );
}
