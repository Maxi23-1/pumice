// Everything about one mod, pack or shader. The technical part is folded away.
import { createSignal, For, Show } from "solid-js";
import { remoteImage } from "../../../api/client";
import { openExternal } from "../../../lib/files";
import { ago, bytes, compact, date, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { back, canBack, navigate } from "../../../lib/router";
import { RemoteIcon } from "../../../ui/art";
import { Badge, Button, Callout, Dialog, ErrorNote, Skeleton } from "../../../ui/kit";
import { Rich } from "../../discover/Rich";
import { useInst } from "../data";
import { AddButton } from "./AddButton";
import { categoryName } from "./Catalogue";
import { dayOf } from "./model";

export default function About(props: { id: string }) {
  const d = useInst();
  const p = useQuery("horizon.project", () => ({ id: props.id, instance: d.id }));
  const [picture, setPicture] = createSignal<string>();
  return (
    <div class="rust">
      <div>
        <Button tone="ghost" icon="arrow-left" onClick={() => (canBack() ? back() : navigate(d.at("mods/browse")))}>
          {t("common.back")}
        </Button>
      </div>
      <Show when={p.error()}>
        <ErrorNote error={p.error()} retry={p.refetch} />
      </Show>
      <Show when={p()} fallback={<Show when={!p.error()}><Skeleton h="300px" r="18px" /></Show>}>
        {(x) => (
          <>
            <header class="rust-about">
              <RemoteIcon url={x().icon} name={x().name} size={84} />
              <div class="grow">
                <h2>{x().name}</h2>
                <div class="muted">{t("rust.by", { name: x().authors.join(", ") })}</div>
                <p class="soft">{x().summary}</p>
              </div>
              <AddButton hit={x()} size="l" />
            </header>
            <div class="row gap-s wrap">
              <Badge icon="download">{compact(x().downloads)}</Badge>
              <Show when={x().updated}>
                <Badge icon="clock">{ago(dayOf(x().updated!))}</Badge>
              </Show>
              <For each={x().categories}>{(c) => <Badge>{categoryName(c)}</Badge>}</For>
            </div>
            <Show when={x().fit === "checked"}>
              <Callout tone="info" title={t("rust.maybe")}>
                {t("rust.maybeHint")}
              </Callout>
            </Show>
            <Show when={x().fullAccess}>
              <Callout tone="warn" icon="shield-alert" title={t("rust.accessTitle")}>
                {t("rust.accessBody")}
              </Callout>
            </Show>
            <Show when={x().screenshots.length}>
              <div class="rust-shots">
                <For each={x().screenshots}>
                  {(s) => (
                    <button type="button" aria-label={t("rust.bigger")} onClick={() => setPicture(s)}>
                      <img src={remoteImage(s, 640)} alt="" loading="lazy" decoding="async" />
                    </button>
                  )}
                </For>
              </div>
            </Show>
            <Show when={x().description}>
              <Rich text={x().description} />
            </Show>
            <details class="card rust-more" data-pad>
              <summary>{t("rust.details")}</summary>
              <dl class="ins-facts">
                <div>
                  <dt>{t("rust.f_version")}</dt>
                  <dd class="num">{x().version}</dd>
                </div>
                <div>
                  <dt>{t("rust.f_license")}</dt>
                  <dd>{x().license}</dd>
                </div>
                <div>
                  <dt>{t("rust.f_how")}</dt>
                  <dd>{t(x().fullAccess ? "rust.f_native" : x().kind === "mod" ? "rust.f_wasm" : "rust.f_files")}</dd>
                </div>
                <div>
                  <dt>{t("rust.f_source")}</dt>
                  <dd>
                    <button type="button" class="ins-link" onClick={() => void openExternal(x().source)}>
                      {x().source.replace(/^https:\/\//, "")}
                    </button>
                  </dd>
                </div>
              </dl>
              <h3>{t("rust.versions")}</h3>
              <For each={x().versions}>
                {(v) => (
                  <div class="rust-change">
                    <div class="row gap-s">
                      <b class="num">{v.version}</b>
                      <span class="muted">
                        {v.published ? date(dayOf(v.published)) : ""} · {bytes(v.size)}
                      </span>
                    </div>
                    <Show when={v.changelog}>
                      <Rich text={v.changelog} />
                    </Show>
                  </div>
                )}
              </For>
            </details>
          </>
        )}
      </Show>
      <Dialog open={!!picture()} onClose={() => setPicture()} title={p()?.name ?? ""} width={1100}>
        <img class="rust-big" src={remoteImage(picture(), 1600)} alt="" />
      </Dialog>
    </div>
  );
}
