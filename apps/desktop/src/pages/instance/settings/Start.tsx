// The window, and where a start leads.
import { createMemo, Show } from "solid-js";
import { t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { appSettings } from "../../../lib/state";
import { play } from "../../../shell/actions";
import { Select, Setting, Switch, TextField, toastError } from "../../../ui/kit";
import { Group } from "../../settings/parts";
import { useInst } from "../data";
import { isRust } from "../rust/tabs";
import { Follow, override } from "./Settings";

const SIZES = ["854x480", "1280x720", "1600x900", "1920x1080", "2560x1440"];

export default function Start() {
  const d = useInst();
  const o = () => d.inst().overrides ?? {};
  const g = () => appSettings()?.game;
  const w = () => o().width ?? g()?.width ?? 1280;
  const h = () => o().height ?? g()?.height ?? 720;
  const full = () => o().fullscreen ?? g()?.fullscreen ?? false;
  const accounts = useQuery("accounts.list", () => ({}), { on: ["accountsChanged"] });
  const worlds = useQuery("worlds.list", () => ({ instance: d.id }), { on: (e) => e.type === "worldsChanged" && e.instance === d.id });
  const servers = useQuery("servers.list", () => ({ instance: d.id }), { on: ["serversChanged"] });
  const size = () => `${w()}x${h()}`;
  const targets = createMemo(() => [
    ...(worlds() ?? []).map((x) => ({ value: `w:${x.folder}`, label: x.name, icon: "globe" as const, group: t("instance.worldsTab") })),
    ...(servers() ?? []).filter((s) => s.address).map((s) => ({ value: `s:${s.address}`, label: s.name, icon: "server" as const, group: t("instance.serversTab") })),
  ]);
  const dim = (key: "width" | "height") => (v: string) => {
    const n = Math.round(Number(v));
    if (n >= 320 && n <= 16384) void override(d, { width: w(), height: h(), [key]: n }).catch(toastError);
  };
  return (
    <>
      <Group title={t("instance.window")}>
        <Follow title={t("instance.fullscreen")} hint={t("instance.fullscreenHint")} own={o().fullscreen != null} onReset={() => override(d, { fullscreen: null })}>
          <Switch checked={full()} label={t("instance.fullscreen")} onChange={(v) => override(d, { fullscreen: v })} />
        </Follow>
        <Follow title={t("instance.size")} hint={full() ? t("instance.sizeFull") : undefined} own={o().width != null || o().height != null} onReset={() => override(d, { width: null, height: null })}>
          <Select
            value={SIZES.includes(size()) ? size() : ""}
            placeholder={t("instance.sizeOwn")}
            label={t("instance.size")}
            options={SIZES.map((s) => ({ value: s, label: s.replace("x", " × ") }))}
            onChange={(s) => {
              const [width, height] = s.split("x").map(Number);
              void override(d, { width, height });
            }}
          />
          <TextField value={String(w())} type="number" aria-label={t("instance.width")} onCommit={dim("width")} fieldStyle={{ width: "82px" }} />
          <span class="muted">×</span>
          <TextField value={String(h())} type="number" aria-label={t("instance.height")} onCommit={dim("height")} fieldStyle={{ width: "82px" }} />
        </Follow>
      </Group>
      <Group title={t("instance.starting_")}>
        <Setting title={t("instance.jumpIn")} hint={t("instance.jumpInHint")}>
          <Show when={targets().length} fallback={<span class="muted">{t("instance.noTargets")}</span>}>
            <Select
              value={undefined as string | undefined}
              placeholder={t("instance.chooseTarget")}
              label={t("instance.jumpIn")}
              icon="play"
              options={targets()}
              onChange={(v) => void play(d.id, v!.startsWith("w:") ? { type: "world", folder: v!.slice(2) } : { type: "server", address: v!.slice(2) })}
              style={{ width: "230px" }}
            />
          </Show>
        </Setting>
        <Setting title={t("instance.account")} hint={t("instance.accountHint")}>
          <Select
            value={o().account ?? ""}
            label={t("instance.account")}
            options={[{ value: "", label: t("instance.accountActive") }, ...(accounts() ?? []).map((a) => ({ value: a.id, label: a.name }))]}
            onChange={(v) => void override(d, { account: v || null })}
            style={{ width: "230px" }}
          />
        </Setting>
      </Group>
      <Group title={t("instance.whilePlaying")}>
        <Show when={!isRust(d)}>
          <Follow title={t("instance.record")} hint={t("instance.recordHint")} own={o().recordPerformance != null} onReset={() => override(d, { recordPerformance: null })}>
            <Switch checked={o().recordPerformance ?? g()?.recordPerformance ?? false} label={t("instance.record")} onChange={(v) => override(d, { recordPerformance: v })} />
          </Follow>
        </Show>
        <Follow title={t("instance.priority")} hint={t("instance.priorityHint")} own={o().highPriority != null} onReset={() => override(d, { highPriority: null })}>
          <Switch checked={o().highPriority ?? g()?.highPriority ?? false} label={t("instance.priority")} onChange={(v) => override(d, { highPriority: v })} />
        </Follow>
      </Group>
    </>
  );
}
