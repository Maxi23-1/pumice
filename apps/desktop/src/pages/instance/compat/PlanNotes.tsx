// What the check says about a plan: shown before installing or updating, wherever a plan is shown.
import { For, Show } from "solid-js";
import type { InstallPlan } from "../../../api/types";
import { t, tx } from "../../../lib/i18n";
import { Icon } from "../../../ui/kit";
import { ICONS, TONES } from "./tones";
import "./compat.css";

/** Whether the plan has something that a person should see before it happens. */
export const planTells = (p: InstallPlan) => !!p.findings?.length || !!p.held?.length || p.steps.some((s) => s.insteadOf);

export function PlanNotes(props: { plan: InstallPlan | undefined }) {
  const older = () => props.plan?.steps.filter((s) => s.insteadOf) ?? [];
  return (
    <Show when={props.plan && planTells(props.plan)}>
      <div class="list" data-part="plan-notes" aria-label={t("check.planTitle")}>
        <For each={props.plan!.findings}>
          {(f) => (
            <div class="ins-problem cmp-note" data-tone={TONES[f.certainty]}>
              <Icon name={ICONS[f.certainty]} />
              <span class="grow">{tx(f.message)}</span>
            </div>
          )}
        </For>
        <For each={older()}>
          {(s) => (
            <div class="ins-problem cmp-note" data-tone="accent">
              <Icon name="wand-sparkles" />
              <span class="grow">
                <b>{s.title}</b> {t("check.planOlder", { version: s.version, newest: s.insteadOf!, why: tx(s.because) })}
              </span>
            </div>
          )}
        </For>
        <For each={props.plan!.held}>
          {(h) => (
            <div class="ins-problem cmp-note" data-tone="accent">
              <Icon name="pin" />
              <span class="grow">{t("check.held", { name: h.title, why: tx(h.because) })}</span>
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}
