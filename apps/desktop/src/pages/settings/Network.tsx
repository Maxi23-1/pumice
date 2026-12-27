import { t } from "../../lib/i18n";
import { appSettings, setSettings } from "../../lib/state";
import { Select, Setting } from "../../ui/kit";
import { SourcesGroup } from "./Sources";
import { Group } from "./parts";

const MB = 1024 * 1024;

export default function Network() {
  const net = () => appSettings()!.network ?? {};
  return (
    <>
      <Group title={t("shell.set_network")}>
        <Setting title={t("settings.parallel")} hint={t("settings.parallelHint")}>
          <Select
            label={t("settings.parallel")}
            value={net().concurrency ?? 0}
            onChange={(concurrency) => void setSettings({ network: { concurrency } })}
            options={[0, 4, 8, 16, 32, 48].map((v) => ({ value: v, label: v ? String(v) : t("common.auto") }))}
            style={{ width: "170px" }}
          />
        </Setting>
        <Setting title={t("settings.limit")} hint={t("settings.limitHint")}>
          <Select
            label={t("settings.limit")}
            value={net().limitBps ?? 0}
            onChange={(limitBps) => void setSettings({ network: { limitBps } })}
            options={[0, 1, 2, 5, 10, 25, 50].map((v) => ({ value: v * MB, label: v ? `${v} MB/s` : t("settings.noLimit") }))}
            style={{ width: "170px" }}
          />
        </Setting>
      </Group>
      <SourcesGroup />
    </>
  );
}
