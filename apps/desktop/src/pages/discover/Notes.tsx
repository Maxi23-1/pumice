// Notes shown above results and on project pages.
import { Match, Show, Switch } from "solid-js";
import { t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate } from "../../lib/router";
import { instanceById } from "../../lib/state";
import { Button, Callout } from "../../ui/kit";
import { add, packWorld } from "./install";
import { type Kind, modLoaders } from "./model";

/** Things worth knowing before choosing: a missing mod loader, a missing shader mod. */
export function Notes(props: { kind: Kind; instance: string | undefined }) {
  const i = () => instanceById(props.instance);
  const shaders = useQuery("content.shaderSupport", () => (props.kind === "shaderpack" && i() ? { instance: i()!.id } : undefined), {
    on: (e) => e.type === "contentChanged" && e.instance === props.instance,
  });
  return (
    <Switch>
      <Match when={props.kind === "mod" && i() && !modLoaders(i()!).length}>
        <div class="disc-note">
          <Callout
            tone="warn"
            title={t("discover.noLoader", { name: i()!.name })}
            actions={
              <Button size="s" onClick={() => navigate(`/instance/${encodeURIComponent(i()!.id)}/settings`)}>
                {t("shell.instanceSettings")}
              </Button>
            }
          >
            {t("discover.noLoaderHint")}
          </Callout>
        </div>
      </Match>
      <Match when={props.kind === "shaderpack" && i() && shaders()?.ready === false && shaders()}>
        {(s) => {
          const missing = () => s().suggestions.filter((x) => !x.installed);
          return (
            <div class="disc-note">
              <Callout
                tone="accent"
                icon="sun"
                title={t("discover.shaderFirst", { name: i()!.name })}
                actions={
                  <Show when={missing().length}>
                    <Button
                      size="s"
                      tone="primary"
                      icon="plus"
                      onClick={() => add(i()!.id, missing().map((x) => ({ provider: x.provider, projectId: x.projectId, kind: "mod", title: x.name, iconUrl: null, gameVersions: [], loaders: [], versionId: x.versionId ?? undefined })))}
                    >
                      {t("discover.addNames", { names: missing().map((x) => x.name).join(" + ") })}
                    </Button>
                  </Show>
                }
              >
                {tx(s().message)}
              </Callout>
            </div>
          );
        }}
      </Match>
      <Match when={props.kind === "shaderpack" && i()?.game === "horizon"}>
        <p class="disc-note muted">{t("discover.rustShaders")}</p>
      </Match>
      <Match when={props.kind === "datapack" && i() && !packWorld(i()!.id)}>
        <p class="disc-note muted">{t("discover.datapackNote")}</p>
      </Match>
      <Match when={props.kind === "plugin"}>
        <p class="disc-note muted">{t("discover.pluginNote")}</p>
      </Match>
    </Switch>
  );
}
