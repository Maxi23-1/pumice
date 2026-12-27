import { For } from "solid-js";
import { callRaw } from "../../api/client";
import { pickFolder } from "../../lib/files";
import { availableLanguages, chooseLanguage, t } from "../../lib/i18n";
import { appSettings, setSettings } from "../../lib/state";
import { Button, confirm, Icon, type IconName, Select, Setting, Switch, toast } from "../../ui/kit";
import { Group } from "./parts";

export default function General() {
  const s = () => appSettings()!;
  const changeFolder = async () => {
    const dir = await pickFolder(t("settings.instancesFolder"));
    if (!dir) return;
    const ok = await confirm({ title: t("settings.folderTitle"), body: t("settings.folderBody", { dir }), confirm: t("settings.useFolder") });
    if (!ok) return;
    await setSettings({ dirs: { instances: dir } });
    toast({ tone: "info", title: t("settings.restartNeeded") });
  };
  return (
    <>
      <Group title={t("settings.language")}>
        <Setting title={t("settings.language")} hint={t("settings.languageHint")}>
          <Select
            label={t("settings.language")}
            value={s().language || "auto"}
            onChange={(v) => void chooseLanguage(v === "auto" ? "" : v)}
            options={[{ value: "auto", label: t("settings.systemLanguage") }, ...availableLanguages().map((l) => ({ value: l.id, label: l.name }))]}
            style={{ width: "230px" }}
          />
        </Setting>
      </Group>

      <Group title={t("settings.whilePlaying")} hint={t("settings.whilePlayingHint")} bare>
        <div class="list" role="radiogroup" aria-label={t("settings.whilePlaying")}>
          <For each={["hibernate", "minimize", "keep", "quit"] as const}>
            {(v) => (
              <button type="button" class="list-row" data-hover role="radio" aria-checked={s().onLaunch === v} style={{ width: "100%" }} onClick={() => void setSettings({ onLaunch: v })}>
                <Icon name={({ hibernate: "leaf", minimize: "minimize", keep: "monitor", quit: "log-out" } as const)[v] as IconName} class="muted" />
                <span class="grow">
                  <b>{t(`settings.launch_${v}`)}</b>
                  <span class="muted" style={{ display: "block", "font-size": "var(--p-text-s)" }}>
                    {t(`settings.launch_${v}Hint`)}
                  </span>
                </span>
                <span class="check" aria-checked={s().onLaunch === v} style={{ "border-radius": "99px" }}>
                  <Icon name="check" />
                </span>
              </button>
            )}
          </For>
        </div>
      </Group>

      <Group title={t("settings.window")}>
        <Setting title={t("settings.closeToTray")} hint={t("settings.closeToTrayHint")}>
          <Switch checked={!!s().closeToTray} label={t("settings.closeToTray")} onChange={(v) => setSettings({ closeToTray: v })} />
        </Setting>
        <Setting title={t("settings.checkUpdates")} hint={t("settings.checkUpdatesHint")}>
          <Switch checked={!!s().checkUpdates} label={t("settings.checkUpdates")} onChange={(v) => setSettings({ checkUpdates: v })} />
        </Setting>
      </Group>

      <Group title={t("settings.storage")}>
        <Setting title={t("settings.instancesFolder")} hint={s().dirs?.instances ?? t("settings.instancesDefault")}>
          <Button icon="folder-input" onClick={changeFolder}>
            {t("settings.change")}
          </Button>
        </Setting>
        <Setting title={t("settings.cleanCache")} hint={t("settings.cleanCacheHint")}>
          <Button
            icon="eraser"
            onClick={async () => {
              await callRaw("app.clearCache");
              toast({ tone: "ok", title: t("settings.cacheCleaned") });
            }}
          >
            {t("common.clear")}
          </Button>
        </Setting>
        <Setting title={t("settings.redoOnboarding")} hint={t("settings.redoOnboardingHint")}>
          <Button icon="sparkles" onClick={() => setSettings({ onboarded: false })}>
            {t("common.open")}
          </Button>
        </Setting>
      </Group>
    </>
  );
}
