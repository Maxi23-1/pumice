import { createSignal, For, Show } from "solid-js";
import { callRaw } from "../../../api/client";
import { copyText } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { appSettings } from "../../../lib/state";
import { Button, Callout, TextField, toast } from "../../../ui/kit";
import { Group } from "../../settings/parts";
import { useInst } from "../data";
import { Follow, override } from "./Settings";

/** Split a command line the way a shell would, quotes included. */
export function splitArgs(s: string): string[] {
  return [...s.matchAll(/(?:[^\s"]+|"[^"]*")+/g)].map((m) => m[0].replace(/"([^"]*)"/g, "$1"));
}
const joinArgs = (l: string[] | null | undefined) => (l ?? []).map((a) => (/\s/.test(a) ? `"${a}"` : a)).join("\n");

export default function Expert() {
  const d = useInst();
  const o = () => d.inst().overrides ?? {};
  const g = () => appSettings()?.game;
  const Args = (p: { field: "jvmArgs" | "gameArgs"; title: string; hint: string; sample: string }) => (
    <Follow stack title={t(p.title)} hint={t(p.hint)} own={o()[p.field] != null} onReset={() => override(d, { [p.field]: null })}>
      <textarea
        class="field mono"
        rows={3}
        spellcheck={false}
        aria-label={t(p.title)}
        placeholder={p.sample}
        value={joinArgs(o()[p.field] ?? g()?.[p.field])}
        onChange={(e) => void override(d, { [p.field]: splitArgs(e.currentTarget.value) })}
      />
    </Follow>
  );
  const Hook = (p: { field: "preLaunch" | "wrapper" | "postExit"; sample: string }) => (
    <Follow title={t(`instance.hook_${p.field}`)} hint={t(`instance.hook_${p.field}Hint`)} own={o()[p.field] != null} onReset={() => override(d, { [p.field]: null })}>
      <TextField class="mono" value={o()[p.field] ?? g()?.[p.field] ?? ""} placeholder={p.sample} aria-label={t(`instance.hook_${p.field}`)} onCommit={(v) => void override(d, { [p.field]: v })} fieldStyle={{ width: "300px" }} />
    </Follow>
  );
  return (
    <>
      <Callout icon="code">{t("instance.expertNote")}</Callout>
      <Group title={t("instance.arguments")}>
        <Args field="jvmArgs" title="instance.jvmArgs" hint="instance.jvmArgsHint" sample="-Dfile.encoding=UTF-8" />
        <Args field="gameArgs" title="instance.gameArgs" hint="instance.gameArgsHint" sample="--demo" />
      </Group>
      <Env />
      <Group title={t("instance.hooks")} hint={t("instance.hooksHint")}>
        <Hook field="preLaunch" sample="backup.bat" />
        <Hook field="wrapper" sample="gamemoderun" />
        <Hook field="postExit" sample="sync.bat" />
      </Group>
      <Command />
    </>
  );
}

function Env() {
  const d = useInst();
  const env = () => Object.entries((d.inst().overrides?.env ?? {}) as Record<string, string>);
  const [name, setName] = createSignal("");
  const [value, setValue] = createSignal("");
  const save = (list: [string, string][]) => override(d, { env: Object.fromEntries(list) });
  const add = () => {
    const n = name().trim();
    if (!/^[^=\s]+$/.test(n)) return;
    void save([...env().filter(([k]) => k !== n), [n, value()]]);
    setName("");
    setValue("");
  };
  return (
    <Group title={t("instance.env")} hint={t("instance.envHint")}>
      <div class="ins-env">
        <For each={env()}>
          {([k, v]) => (
            <div class="row gap-s">
              <code class="mono truncate" style={{ width: "200px" }}>
                {k}
              </code>
              <TextField size="s" class="mono" value={String(v)} aria-label={k} onCommit={(x) => void save(env().map(([a, b]) => (a === k ? [a, x] : [a, b])))} fieldClass="grow" />
              <Button size="s" tone="ghost" icon="x" tip={t("common.remove")} onClick={() => void save(env().filter(([a]) => a !== k))} />
            </div>
          )}
        </For>
        <form
          class="row gap-s"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <TextField size="s" class="mono" value={name()} onInput={setName} placeholder={t("instance.envName")} aria-label={t("instance.envName")} fieldStyle={{ width: "200px" }} />
          <TextField size="s" class="mono" value={value()} onInput={setValue} placeholder={t("instance.envValue")} aria-label={t("instance.envValue")} fieldClass="grow" />
          <Button size="s" type="submit" icon="plus" disabled={!name().trim()}>
            {t("common.add")}
          </Button>
        </form>
      </div>
    </Group>
  );
}

function Command() {
  const d = useInst();
  const [text, setText] = createSignal<string>();
  const show = async () => {
    setText(((await callRaw("game.command", { instance: d.id })) as { line: string }).line);
  };
  return (
    <Group
      title={t("instance.command")}
      hint={t("instance.commandHint")}
      end={
        <Show when={text()} fallback={<Button size="s" onClick={show}>{t("instance.showCommand")}</Button>}>
          <Button
            size="s"
            icon="copy"
            onClick={async () => {
              await copyText(text()!);
              toast({ tone: "ok", title: t("common.copied") });
            }}
          >
            {t("common.copy")}
          </Button>
        </Show>
      }
      bare
    >
      <Show when={text()}>
        <pre class="ins-report-text selectable mono">{text()}</pre>
      </Show>
    </Group>
  );
}
