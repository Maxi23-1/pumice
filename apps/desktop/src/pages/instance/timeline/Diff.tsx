// What is different between two points, as a player would tell it.
import { createMemo, createSignal, For, type JSX, Show } from "solid-js";
import type { ChangeOp, FileChange, FileKind, ItemChange, KeyChange, TimelineDiff } from "../../../api/types";
import { bytes, num, t } from "../../../lib/i18n";
import { Button, Checkbox, Icon, type IconName } from "../../../ui/kit";
import { useInst } from "../data";
import { EntryIcon, shortVersion } from "../parts";
import { degrees, optionName, optionValue, setupRows } from "./model";

const CONTENT: Partial<Record<FileKind, string>> = { mods: "mod", resourcepacks: "resourcepack", shaderpacks: "shaderpack", datapacks: "datapack" };
const FILE_ICON: Partial<Record<FileKind, IconName>> = { config: "sliders-horizontal", options: "gamepad-2", servers: "server", scripts: "code", world: "globe" };
const SIGN: Record<ChangeOp, IconName> = { added: "plus", removed: "minus", updated: "arrow-up", enabled: "check", disabled: "ban", renamed: "pencil" };

/** One thing that can be taken back on its own. */
export interface Part {
  id: string;
  name: string;
  only: string[];
}
const pathsOf = (i: ItemChange) => [...new Set([i.pathBefore, i.pathAfter].filter((p): p is string => !!p))];
const itemPart = (i: ItemChange): Part => ({ id: pathsOf(i).join("|"), name: i.name, only: pathsOf(i) });
const filePart = (f: FileChange): Part => ({ id: f.path, name: fileName(f), only: [f.path] });

export function fileName(f: Pick<FileChange, "path" | "kind">): string {
  if (f.path === "options.txt") return t("timeline.gameOptions");
  if (f.kind === "servers") return t("timeline.serverList");
  return f.path.slice(f.path.lastIndexOf("/") + 1);
}

export function partsOf(diff: TimelineDiff): Part[] {
  return [...diff.items.map(itemPart), ...diff.files.map(filePart), ...(diff.setup.length ? [{ id: "setup", name: t("timeline.launchSettings"), only: ["setup"] }] : [])];
}

interface Actions {
  /** Offer to take back a single change. */
  onTake?: (p: Part) => unknown;
  takeTip?: string;
  /** Selection mode. */
  picked?: ReadonlySet<string>;
  onPick?: (ids: string[], on: boolean) => void;
}

export function DiffView(props: { diff: TimelineDiff } & Actions) {
  const d = () => props.diff;
  const groups = createMemo(() => {
    const files = (f: (x: FileChange) => boolean) => d().files.filter(f);
    return [
      { id: "options", title: t("timeline.gameOptions"), files: files((f) => f.kind === "options") },
      { id: "configs", title: t("timeline.configs"), files: files((f) => f.kind === "config" || f.kind === "scripts") },
      { id: "other", title: t("timeline.otherFiles"), files: files((f) => !["options", "config", "scripts"].includes(f.kind)) },
    ].filter((g) => g.files.length);
  });
  const small = () => d().files.length <= 3;
  return (
    <div class="tl-diff">
      <Show when={d().setup.length}>
        <Group title={t("timeline.launchSettings")} ids={["setup"]} {...props}>
          <Row part={{ id: "setup", name: t("timeline.launchSettings"), only: ["setup"] }} {...props}>
            <span class="tl-ico">
              <Icon name="settings-2" />
            </span>
            <div class="grow">
              <Keys list={setupRows(d().setup)} />
            </div>
          </Row>
        </Group>
      </Show>
      <Show when={d().items.length}>
        <Group title={t("timeline.modsAndPacks")} count={d().items.length} ids={d().items.map((i) => itemPart(i).id)} {...props}>
          <For each={d().items}>{(i) => <Item i={i} {...props} />}</For>
        </Group>
      </Show>
      <For each={groups()}>
        {(g) => (
          <Group title={g.title} count={g.id === "options" ? undefined : g.files.length} ids={g.files.map((f) => f.path)} {...props}>
            <For each={g.files}>{(f) => <File f={f} open={small() && !props.onPick} {...props} />}</For>
          </Group>
        )}
      </For>
      <Show when={d().truncated}>
        <p class="muted">{t("timeline.truncated")}</p>
      </Show>
    </div>
  );
}

function Group(props: { title: string; count?: number; ids: string[]; children: JSX.Element } & Actions) {
  const on = () => props.ids.filter((i) => props.picked?.has(i)).length;
  return (
    <section class="tl-group">
      <header>
        <Show when={props.onPick && props.ids.length > 1}>
          <Checkbox checked={on() === 0 ? false : on() === props.ids.length ? true : "mixed"} onChange={(v) => props.onPick!(props.ids, v)} label={props.title} />
        </Show>
        <h4>{props.title}</h4>
        <Show when={(props.count ?? 0) > 1}>
          <span class="muted num">{num(props.count!)}</span>
        </Show>
      </header>
      {props.children}
    </section>
  );
}

function Row(props: { part: Part; children: JSX.Element; op?: ChangeOp } & Actions) {
  const flip = () => props.onPick?.([props.part.id], !props.picked?.has(props.part.id));
  return (
    <div class="tl-change" data-op={props.op} data-pick={props.onPick ? "" : undefined} onClick={flip}>
      <Show when={props.onPick}>
        <Checkbox checked={!!props.picked?.has(props.part.id)} onChange={flip} label={props.part.name} />
      </Show>
      {props.children}
      <Show when={props.onTake}>
        <Button class="tl-take" size="s" tone="ghost" icon="undo-2" tip={props.takeTip} onClick={() => props.onTake!(props.part) as Promise<void>} />
      </Show>
    </div>
  );
}

function Item(props: { i: ItemChange } & Actions) {
  const inst = useInst();
  const i = () => props.i;
  const mc = () => inst.inst().mcVersion;
  // The file may be there under another version: the picture is the same.
  const icon = createMemo(() => {
    const here = [i().pathAfter, i().pathBefore].map((p) => p && inst.item(p.replace(/\.disabled$/, ""))).find(Boolean);
    return (here || inst.content()?.find((c) => c.entry.name === i().name))?.iconUrl;
  });
  const v = (s?: string | null) => (s ? shortVersion(s, mc()) : "");
  return (
    <Row part={itemPart(i())} op={i().op} {...props}>
      <span class="tl-pic">
        <EntryIcon url={icon()} name={i().name} size={34} kind={CONTENT[i().kind]} />
        <span class="tl-sign" data-op={i().op}>
          <Icon name={SIGN[i().op]} size={11} />
        </span>
      </span>
      <div class="grow">
        <b class="truncate">{i().name}</b>
        <span class="muted">
          <Show when={!props.onPick} fallback={i().op === "updated" && i().versionBefore ? t("timeline.wasVersion", { version: v(i().versionBefore) }) : t(`timeline.was_${i().op}`)}>
          <Show when={i().op === "updated" && v(i().versionBefore) !== v(i().versionAfter)} fallback={`${t(`timeline.op_${i().op}`)}${i().op === "added" || i().op === "removed" ? ` · ${v(i().versionAfter ?? i().versionBefore)}` : ""}`}>
            {v(i().versionBefore)} <Icon name="arrow-right" size={12} class="tl-arrow" /> <b>{v(i().versionAfter)}</b>
          </Show>
          </Show>
        </span>
      </div>
    </Row>
  );
}

function File(props: { f: FileChange; open: boolean } & Actions) {
  const f = () => props.f;
  const text = () => f().text;
  const isOptions = () => f().path === "options.txt";
  const count = () => text()?.keys.length || text()?.lines.filter((l) => l.op !== "same").length || 0;
  const [open, setOpen] = createSignal(props.open);
  const folder = () => f().path.slice(0, Math.max(0, f().path.lastIndexOf("/"))).replace(/^config\/?/, "");
  const note = () => {
    if (props.onPick && f().op !== "updated") return t(`timeline.was_${f().op}`);
    if (count()) return t(text()!.keys.length ? "timeline.settingsChanged" : "timeline.linesChanged", { count: count() });
    const size = f().sizeAfter ?? f().sizeBefore;
    return [t(`timeline.op_${f().op}`), size ? bytes(size) : ""].filter(Boolean).join(" · ");
  };
  return (
    <>
      <Row part={filePart(f())} op={f().op} {...props}>
        <span class="tl-ico">
          <Icon name={FILE_ICON[f().kind] ?? "file-text"} />
        </span>
        <Show
          when={count() && !props.onPick}
          fallback={
            <div class="grow">
              <b class="truncate">{fileName(f())}</b>
              <span class="muted">{note()}</span>
            </div>
          }
        >
          <button type="button" class="tl-file grow" aria-expanded={open()} onClick={() => setOpen(!open())}>
            <span class="grow">
              <b class="truncate">{fileName(f())}</b>
              <span class="muted truncate">{[f().op === "updated" ? "" : t(`timeline.op_${f().op}`), note(), folder()].filter(Boolean).join(" · ")}</span>
            </span>
            <Icon name={open() ? "chevron-up" : "chevron-down"} size={16} class="muted" />
          </button>
        </Show>
      </Row>
      <Show when={open() && !props.onPick && count()}>
        <div class="tl-inside">
          <Show when={text()!.keys.length} fallback={<Lines f={f()} />}>
            <Keys list={isOptions() ? text()!.keys.map((k) => ({ key: optionName(k.key), before: k.before && (degrees(k.key, k.before) ?? optionValue(k.before)), after: k.after && (degrees(k.key, k.after) ?? optionValue(k.after)) })) : text()!.keys} raw={!isOptions()} />
          </Show>
          <Show when={text()!.truncated}>
            <p class="muted">{t("timeline.truncated")}</p>
          </Show>
        </div>
      </Show>
    </>
  );
}

export const Keys = (props: { list: KeyChange[]; raw?: boolean }) => (
  <div class="tl-keys">
    <For each={props.list}>
      {(k) => (
        <div>
          <span class="tl-key" classList={{ mono: props.raw }}>
            {k.key}
          </span>
          <span class="tl-values" classList={{ mono: props.raw }}>
            <Show when={k.before != null} fallback={<em>{t("timeline.notSet")}</em>}>
              <del>{k.before}</del>
            </Show>
            <Icon name="arrow-right" size={13} />
            <Show when={k.after != null} fallback={<em>{t("timeline.notSet")}</em>}>
              <ins>{k.after}</ins>
            </Show>
          </span>
        </div>
      )}
    </For>
  </div>
);

const Lines = (props: { f: FileChange }) => (
  <div class="tl-lines mono selectable">
    <For each={props.f.text!.lines}>
      {(l) => (
        <div data-op={l.op}>
          <span class="num" aria-hidden="true">
            {l.line}
          </span>
          <span>{l.op === "added" ? "+" : l.op === "removed" ? "−" : " "}</span>
          <span>{l.text}</span>
        </div>
      )}
    </For>
  </div>
);
