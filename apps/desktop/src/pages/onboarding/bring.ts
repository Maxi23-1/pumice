// Bringing instances from other launchers while the first steps go on. It must not end with the
// step that started it, so the state lives here.
import { createSignal } from "solid-js";
import { callRaw } from "../../api/client";
import type { TaskInfo } from "../../api/types";
import { tasks, waitTask } from "../../lib/state";
import { toastError } from "../../ui/kit";

export interface Detected {
  launcher: string;
  name: string;
  path: string;
  instances: number;
  bytes?: number | null;
}
interface Job {
  from: Detected;
  state: "waiting" | "running" | "done" | "failed";
  task?: TaskInfo;
}

const [found, setFound] = createSignal<Detected[]>();
const [picked, setPicked] = createSignal<string[]>([]);
const [jobs, setJobs] = createSignal<Job[]>([]);
export { found, jobs, picked };

export async function look() {
  if (found()) return;
  try {
    setFound(((await callRaw("importers.detect")) as Detected[]).filter((d) => d.instances > 0));
  } catch {
    setFound([]);
  }
}
const known = (path: string) => jobs().find((j) => j.from.path === path);
export const stateOf = (path: string) => known(path)?.state;
export const toggle = (path: string) => !["waiting", "running", "done"].includes(stateOf(path) ?? "") && setPicked((l) => (l.includes(path) ? l.filter((x) => x !== path) : [...l, path]));

export const busy = () => jobs().some((j) => j.state === "waiting" || j.state === "running");
export const brought = () => jobs().reduce((n, j) => n + (j.state === "done" ? j.from.instances : 0), 0);
/** The task at work, as the core reports it. */
export const now = () => {
  const j = jobs().find((x) => x.state === "running");
  return j && { name: j.from.name, task: tasks().find((x) => x.id === j.task?.id) ?? j.task };
};

let working = false;
/** Copy everything that was ticked, one launcher after the other. */
export async function bring() {
  const list = (found() ?? []).filter((d) => picked().includes(d.path));
  setPicked([]);
  setJobs((l) => [...l.filter((j) => !list.includes(j.from)), ...list.map((from): Job => ({ from, state: "waiting" }))]);
  if (working) return;
  working = true;
  const set = (path: string, patch: Partial<Job>) => setJobs((l) => l.map((j) => (j.from.path === path ? { ...j, ...patch } : j)));
  for (let j = jobs().find((x) => x.state === "waiting"); j; j = jobs().find((x) => x.state === "waiting")) {
    const { path, launcher } = j.from;
    set(path, { state: "running" });
    try {
      const task = (await callRaw("importers.run", { launcher, path })) as TaskInfo;
      set(path, { task });
      await waitTask(task);
      set(path, { state: "done" });
    } catch (e) {
      set(path, { state: "failed" });
      toastError(e);
    }
  }
  working = false;
}
