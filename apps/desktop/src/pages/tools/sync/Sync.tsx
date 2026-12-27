import { Match, Switch } from "solid-js";
import { useRaw } from "../../../lib/query";
import { segments } from "../../../lib/router";
import type { SyncGroup } from "../api";
import { Editor } from "./Editor";
import { Groups } from "./Groups";
import "./sync.css";

export default function Sync() {
  const groups = useRaw<SyncGroup[]>("sync.groups", () => ({}), { on: (e) => (e.type === "custom" && e.topic === "sync") || e.type === "instancesChanged" });
  const id = () => segments()[2];
  const saved = () => groups()?.find((g) => g.id === id());
  return (
    <Switch fallback={<Groups groups={groups} />}>
      <Match when={id() === "new"}>
        <Editor onSaved={groups.refetch} />
      </Match>
      {/* By id, so a refresh of the list does not throw away what is being edited. */}
      <Match when={saved()?.id} keyed>
        {(_) => <Editor group={saved()} onSaved={groups.refetch} />}
      </Match>
    </Switch>
  );
}
