// After Rust Edition closed by itself. The usual explanations are about Java, so this one only says what
// helps here: the mods, the version, and where the report is.
import { For, Show } from "solid-js";
import { copyText, openExternal } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { runTask } from "../../../lib/state";
import { openFolder, play } from "../../../shell/actions";
import { Button, Icon, type IconName, toast } from "../../../ui/kit";
import { useInst } from "../data";
import { anonymous } from "./report";
import "./rust.css";

export function RustCrash(props: { session?: string; file?: string; onClose: () => void }) {
  const d = useInst();
  d.dismissCrash();
  const a = useQuery("crash.analyze", () => ({ instance: d.id, ...(props.file ? { file: props.file } : { session: props.session }) }));
  const steps = (): { id: string; icon: IconName; label: string; run: () => unknown }[] => [
    { id: "again", icon: "play", label: t("common.play"), run: () => play(d.id) },
    ...(d.rust()?.items.some((m) => m.enabled) ? [{ id: "mods", icon: "blocks" as const, label: t("rust.see"), run: () => navigate(d.at("mods")) }] : []),
    ...(d.rustState()?.previous
      ? [{ id: "version", icon: "undo-2" as const, label: t("rust.goBack"), run: async () => d.rustState.set(await runTask("horizon.choose", { instance: d.id, build: d.rustState()!.previous!.id })) }]
      : []),
    { id: "report", icon: "folder-open", label: t("common.openFolder"), run: () => openFolder(d.id, d.last()?.crashReport ? "crash-reports" : "logs") },
    { id: "tell", icon: "message-square", label: t("rust.tellHorizon"), run: () => openExternal("https://github.com/horizon-rust/horizon/issues") },
  ];
  return (
    <div class="rust">
      <div class="row gap-s">
        <Button tone="ghost" icon="arrow-left" tip={t("instance.backToLog")} onClick={props.onClose} />
        <h2>{t("rust.crashTitle")}</h2>
      </div>
      <p class="soft">{t("rust.crashBody")}</p>
      <div class="list rust-list">
        <For each={steps()}>
          {(s) => (
            <div class="rust-row">
              <Icon name={s.icon} size={20} />
              <span class="rust-row-text">
                <b>{t(`rust.crash_${s.id}`)}</b>
                <span class="muted rust-summary">{t(`rust.crash_${s.id}Hint`)}</span>
              </span>
              <Button onClick={() => s.run() as Promise<void>}>{s.label}</Button>
            </div>
          )}
        </For>
      </div>
      <Show when={a()}>
        {(x) => (
          <details class="card rust-more" data-pad>
            <summary>{t("rust.details")}</summary>
            <pre class="mono selectable rust-report">{anonymous(x().stackTrace || x().report)}</pre>
            <Button
              size="s"
              icon="copy"
              onClick={async () => {
                await copyText(anonymous(x().report));
                toast({ tone: "ok", title: t("instance.reportCopied") });
              }}
            >
              {t("instance.copyReport")}
            </Button>
          </details>
        )}
      </Show>
    </div>
  );
}
