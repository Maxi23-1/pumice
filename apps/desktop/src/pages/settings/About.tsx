import { Show } from "solid-js";
import { callRaw, inApp } from "../../api/client";
import { copyText, openExternal } from "../../lib/files";
import { bytes, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { checkForUpdate, installUpdate, update } from "../../lib/updates";
import { Logo } from "../../ui/art";
import { Button, Callout, Icon, Setting, toast } from "../../ui/kit";
import { Group } from "./parts";

const REPO = "https://github.com/Maxi23-1/pumice";

export default function About() {
  const info = useQuery("app.info");
  const diagnostics = async () => {
    await copyText((await callRaw("app.diagnostics")) as string);
    toast({ tone: "ok", title: t("common.copied"), body: t("settings.diagnosticsCopied") });
  };
  return (
    <>
      <div class="card row" data-pad style={{ gap: "20px" }}>
        <Logo size={72} />
        <div class="grow">
          <h2 style={{ "font-size": "var(--p-text-2xl)", "font-weight": 700, "letter-spacing": "-.02em" }}>Pumice {info()?.version}</h2>
          <p class="soft">{t("settings.tagline")}</p>
          <p class="muted" style={{ "font-size": "var(--p-text-s)", "margin-top": "6px" }}>
            {t("settings.notOfficial")}
          </p>
        </div>
        <Show when={inApp}>
          <Button tone="soft" icon="refresh-cw" onClick={checkForUpdate}>
            {t("settings.checkNow")}
          </Button>
        </Show>
      </div>
      <Show when={update() !== undefined}>
        <Show when={update()} fallback={<Callout tone="ok">{t("settings.upToDate")}</Callout>}>
          {(u) => (
            <Callout
              tone="accent"
              title={t("settings.updateReady", { version: u().version })}
              actions={
                <Show
                  when={u().canInstall}
                  fallback={
                    <Button tone="primary" icon="external-link" onClick={() => openExternal(`${REPO}/releases/latest`)}>
                      {t("common.open")}
                    </Button>
                  }
                >
                  <Button tone="primary" onClick={installUpdate}>
                    {t("settings.updateNow")}
                  </Button>
                </Show>
              }
            >
              <Show when={u().notes.startsWith("https://")} fallback={u().notes}>
                <Button size="s" tone="ghost" icon="external-link" onClick={() => openExternal(u().notes)}>
                  {t("discover.whatsNew")}
                </Button>
              </Show>
            </Callout>
          )}
        </Show>
      </Show>
      <Group title={t("settings.thisComputer")}>
        <Setting title={t("settings.processor")}>
          <span class="soft">{info()?.cpu}</span>
        </Setting>
        <Setting title={t("shell.memory")}>
          <span class="soft">{info() ? bytes(info()!.totalRamMb * 1024 * 1024) : ""}</span>
        </Setting>
        <Show when={info()?.portable}>
          <Setting title={t("settings.portable")} hint={t("settings.portableHint")}>
            <Icon name="usb" />
          </Setting>
        </Show>
        <Setting title={t("settings.dataFolder")} hint={<span class="mono selectable">{info()?.dataDir}</span>}>
          <Button icon="folder-open" onClick={() => callRaw("app.openDataFolder")}>
            {t("common.open")}
          </Button>
        </Setting>
        <Setting title={t("settings.diagnostics")} hint={t("settings.diagnosticsHint")}>
          <Button icon="clipboard" onClick={diagnostics}>
            {t("common.copy")}
          </Button>
        </Setting>
      </Group>
      <Group title={t("settings.project")}>
        <Setting title={t("settings.sourceCode")} hint="GPL-3.0-or-later">
          <Button icon="external-link" onClick={() => openExternal(REPO)}>
            GitHub
          </Button>
        </Setting>
        <Setting title={t("settings.report")} hint={t("settings.reportHint")}>
          <Button icon="bug" onClick={() => openExternal(`${REPO}/issues/new/choose`)}>
            {t("settings.reportButton")}
          </Button>
        </Setting>
        <Setting title={t("settings.licences")} hint={t("settings.licencesHint")}>
          <Button icon="external-link" onClick={() => openExternal(`${REPO}/blob/main/docs/third-party.md`)}>
            {t("common.open")}
          </Button>
        </Setting>
      </Group>
    </>
  );
}
