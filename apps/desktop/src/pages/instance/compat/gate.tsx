// Asked before the game starts, and only when it is sure to crash.
import { createSignal, For, Show } from "solid-js";
import { render } from "solid-js/web";
import { call } from "../../../api/client";
import type { CompatReport } from "../../../api/types";
import { t, tx } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { instanceById } from "../../../lib/state";
import { Button, Dialog, Icon } from "../../../ui/kit";
import { applyAll } from "./act";
import "./compat.css";

/** The check is almost always known already. Nobody should wait for it to play. */
const PATIENCE = 2500;

/** False when somebody decided not to play. */
export async function mayPlay(id: string): Promise<boolean> {
  const loader = instanceById(id)?.loader;
  if (!loader) return true;
  const late = new Promise<undefined>((done) => setTimeout(done, PATIENCE));
  const report = await Promise.race([call("compat.check", { instance: id }).catch(() => undefined), late]);
  return report?.verdict !== "will_crash" || ask(id, report);
}

function ask(id: string, report: CompatReport): Promise<boolean> {
  return new Promise((resolve) => {
    const host = document.body.appendChild(document.createElement("div"));
    const done = (play: boolean) => {
      dispose();
      host.remove();
      resolve(play);
    };
    const dispose = render(() => <Question id={id} report={report} done={done} />, host);
  });
}

function Question(props: { id: string; report: CompatReport; done: (play: boolean) => void }) {
  const [report, setReport] = createSignal(props.report);
  const [busy, setBusy] = createSignal(false);
  const bad = () => report().findings.filter((f) => f.certainty === "will_crash");
  const fix = async () => {
    setBusy(true);
    const r = await applyAll(props.id);
    setBusy(false);
    if (!r) return;
    if (r.verdict !== "will_crash") props.done(true);
    else setReport(r);
  };
  return (
    <Dialog
      open
      width={560}
      title={t("check.gateTitle")}
      onClose={() => !busy() && props.done(false)}
      footer={
        <>
          <Button tone="ghost" disabled={busy()} onClick={() => props.done(true)}>
            {t("check.playAnyway")}
          </Button>
          <Button tone="primary" icon="wand-sparkles" busy={busy()} onClick={fix}>
            {t("check.fixPlay")}
          </Button>
        </>
      }
    >
      <p class="soft">{t("check.gateBody", { count: bad().length })}</p>
      <div class="list cmp-gate">
        <For each={bad().slice(0, 5)}>
          {(f) => (
            <div class="ins-problem" data-tone="danger">
              <Icon name="circle-alert" />
              <span class="grow">
                {tx(f.message)}
                <Show when={f.fixes[0]}>{(x) => <span class="muted cmp-plan">{tx(x().label)}</span>}</Show>
              </span>
            </div>
          )}
        </For>
      </div>
      <button
        type="button"
        class="ins-link"
        onClick={() => {
          props.done(false);
          navigate(`/instance/${encodeURIComponent(props.id)}/compat`);
        }}
      >
        {t("check.seeAll")}
      </button>
    </Dialog>
  );
}
