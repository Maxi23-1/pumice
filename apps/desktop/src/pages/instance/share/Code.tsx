// The whole instance as one line of text.
import { createSignal, Show } from "solid-js";
import { copyText } from "../../../lib/files";
import { num, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { Button, Dialog, ErrorNote, Icon, Skeleton, toast } from "../../../ui/kit";
import { useInst } from "../data";
import { qr } from "./qr";
import { LeftOutList, type What, WhatList } from "./What";

/** Discord cuts off longer messages. */
const MESSAGE = 2000;
/** Phones stop reading larger pictures from a screen. */
const SCAN = 1500;

export function Code(props: { what: What }) {
  const d = useInst();
  const code = useQuery("share.create", () => ({ instance: d.id, include: props.what.include() }), { debounce: 250, on: (e) => e.type === "contentChanged" && e.instance === d.id });
  const [scan, setScan] = createSignal(false);
  const copy = async (text: string, title: string) => {
    await copyText(text);
    toast({ tone: "ok", title, body: t("share.copiedBody") });
  };
  const stale = () => code.loading() || !!code.error();
  return (
    <div class="sh-two">
      <WhatList what={props.what} mods={code() ? t("share.modsIn", { count: code()!.included }) : t("share.modsHint")} />
      <aside class="card sh-out">
        <h3>{t("share.yourCode")}</h3>
        <Show when={code.error()}>{(e) => <ErrorNote error={e()} retry={code.refetch} />}</Show>
        <Show when={code()} fallback={<Show when={!code.error()}><Skeleton h="120px" r="12px" /></Show>}>
          {(c) => (
            <Show when={!code.error()}>
              <div class="sh-code mono" data-stale={stale() ? "" : undefined} dir="ltr">
                {c().code}
              </div>
              <Button tone="primary" size="l" icon="copy" disabled={stale()} onClick={() => copy(c().link, t("share.linkCopied"))}>
                {t("share.copyLink")}
              </Button>
              <div class="row gap-s sh-pair">
                <Button icon="hash" disabled={stale()} onClick={() => copy(c().code, t("share.codeCopied"))}>
                  {t("share.copyCode")}
                </Button>
                <Show when={c().length <= SCAN}>
                  <Button icon="qr-code" disabled={stale()} onClick={() => setScan(true)}>
                    {t("share.qr")}
                  </Button>
                </Show>
              </div>
              <Show when={c().link.length > MESSAGE}>
                <p class="sh-note" data-tone="warn">
                  <Icon name="triangle-alert" size={17} /> {t("share.tooLong", { n: num(c().link.length), max: num(MESSAGE) })}
                </p>
              </Show>
              <LeftOutList items={c().notIncluded} />
              <p class="sh-note">
                <Icon name="info" size={17} /> {t("share.codeHow")}
              </p>
              <p class="sh-note">
                <Icon name="shield-check" size={17} /> {t("share.codeSafe")}
              </p>
              <Dialog open={scan()} onClose={() => setScan(false)} title={t("share.qrTitle")} width={440}>
                <Show when={scan()}>
                  <Picture text={c().link} />
                </Show>
                <p class="soft sh-scan-hint">{t("share.qrHint")}</p>
              </Dialog>
            </Show>
          )}
        </Show>
      </aside>
    </div>
  );
}

/** Dark on light in every theme, or cameras do not find it. */
function Picture(props: { text: string }) {
  const rows = () => qr(props.text) ?? [];
  const path = () => rows().flatMap((r, y) => r.map((on, x) => (on ? `M${x} ${y}h1v1h-1z` : ""))).join("");
  return (
    <svg class="sh-qr" viewBox={`-4 -4 ${rows().length + 8} ${rows().length + 8}`} role="img" aria-label={t("share.qrTitle")} shape-rendering="crispEdges">
      <path d={path()} />
    </svg>
  );
}
