// "Will it start?": what the check of all mods together found, and what to do about it.
import { createMemo, createSignal, For, type JSX, Show } from "solid-js";
import type { CompatReport, Finding } from "../../../api/types";
import { openExternal } from "../../../lib/files";
import { ago, num, t, tx } from "../../../lib/i18n";
import { Badge, Button, Empty, ErrorNote, Icon, MenuButton, Skeleton } from "../../../ui/kit";
import { useInst } from "../data";
import { EntryIcon, Section } from "../parts";
import { discover, sentence } from "../problems";
import { apply, applyAll, mute } from "./act";
import { Knots } from "./Knots";
import { FIX_ICONS, ICONS, TONES } from "./tones";
import "./compat.css";

export default function Compat() {
  const d = useInst();
  const r = d.compat;
  const bad = createMemo(() => (r()?.findings ?? []).filter((f) => f.certainty !== "information"));
  const notes = createMemo(() => (r()?.findings ?? []).filter((f) => f.certainty === "information"));
  return (
    <div class="cmp" data-part="compatibility">
      <Show
        when={r()}
        fallback={
          <Show
            when={r.error()}
            fallback={
              <Show when={d.content() && !d.hasMods()} fallback={<Skeleton h="132px" r="18px" />}>
                <Empty icon="shield-check" title={t("check.noMods")} actions={d.inst().loader ? <Button tone="soft" onClick={() => discover(d.id)}>{t("instance.browseMods")}</Button> : undefined}>
                  {t("check.noModsBody")}
                </Empty>
              </Show>
            }
          >
            <ErrorNote error={r.error()} retry={r.refetch} />
          </Show>
        }
      >
        {(x) => (
          <>
            <Summary r={x()} count={bad().length} />
            <Show when={bad().length}>
              <Section title={t("check.found", { count: bad().length })}>
                <div class="list cmp-list">
                  <For each={bad()}>{(f) => <Row f={f} />}</For>
                </div>
              </Section>
            </Show>
            <Knots findings={bad()} />
            <Show when={notes().length}>
              <Fold title={t("check.notes", { count: notes().length })}>
                <For each={notes()}>{(f) => <Row f={f} />}</For>
              </Fold>
            </Show>
            <Show when={x().muted.length}>
              <Fold title={t("check.muted", { count: x().muted.length })}>
                <For each={x().muted}>{(f) => <Row f={f} muted />}</For>
              </Fold>
            </Show>
          </>
        )}
      </Show>
    </div>
  );
}

const FACES = { ready: ["circle-check", "ok"], careful: ["triangle-alert", "warn"], will_crash: ["circle-x", "danger"] } as const;

function Summary(props: { r: CompatReport; count: number }) {
  const d = useInst();
  const face = () => FACES[props.r.verdict];
  const seen = () => props.r.startedBefore ?? 0;
  return (
    <section class="card cmp-summary" data-tone={face()[1]} data-part="verdict">
      <span class="cmp-face">
        <Icon name={face()[0]} size={34} />
      </span>
      <div class="grow">
        <h2>{t(`check.v_${props.r.verdict}`)}</h2>
        <p class="soft">
          {t(`check.b_${props.r.verdict}`, { count: props.count, mods: props.r.mods })} <Show when={seen()}>{t("check.seen", { count: seen() })}</Show>
        </p>
        <p class="muted cmp-small">
          <Show when={props.r.gameChecked} fallback={t("check.noGame")}>
            {t("check.when", { when: ago(props.r.checkedAt), mods: num(props.r.mods) })}
          </Show>
        </p>
      </div>
      <div class="row gap-s wrap">
        <Button tone="ghost" icon="refresh-cw" busy={d.compat.loading()} onClick={d.recheck}>
          {t("check.again")}
        </Button>
        <Show when={props.r.verdict === "will_crash"}>
          <Button tone="primary" icon="wand-sparkles" onClick={() => applyAll(d.id)}>
            {t("check.fixAll")}
          </Button>
        </Show>
      </div>
    </section>
  );
}

function Row(props: { f: Finding; muted?: boolean }) {
  const d = useInst();
  const [open, setOpen] = createSignal(false);
  const f = () => props.f;
  const first = () => f().fixes[0];
  return (
    <article class="cmp-row" data-tone={TONES[f().certainty]}>
      <div class="cmp-head">
        <Icon name={ICONS[f().certainty]} size={21} />
        <div class="grow">
          <p>{sentence(d, f())}</p>
          <div class="cmp-mods">
            <Badge tone={TONES[f().certainty]}>{t(`check.c_${f().certainty}`)}</Badge>
            <For each={f().mods}>
              {(m) => (
                <span class="cmp-mod">
                  <EntryIcon url={d.item(m.path)?.iconUrl} name={m.name} size={20} />
                  <span class="truncate">{m.name}</span>
                </span>
              )}
            </For>
          </div>
        </div>
        <div class="row gap-s cmp-acts">
          <Show when={!props.muted} fallback={<Button size="s" onClick={() => mute(d.id, f(), false)}>{t("check.unmute")}</Button>}>
            <Show when={first()}>
              {(x) => (
                <Button size="s" tone="soft" icon={FIX_ICONS[x().kind]} onClick={() => apply(x())}>
                  {tx(x().label)}
                </Button>
              )}
            </Show>
            <MenuButton
              size="s"
              tone="ghost"
              icon="ellipsis"
              tip={t("common.more")}
              align="end"
              items={() => [
                ...f().fixes.slice(1).map((x) => ({ label: tx(x.label), icon: FIX_ICONS[x.kind], onSelect: () => void apply(x) })),
                f().fixes.length > 1 && { separator: true as const },
                { label: t("check.mute"), icon: "check", onSelect: () => void mute(d.id, f(), true) },
              ]}
            />
          </Show>
        </div>
      </div>
      <button type="button" class="cmp-why" aria-expanded={open()} onClick={() => setOpen(!open())}>
        <Icon name={open() ? "chevron-up" : "chevron-down"} size={15} />
        {t("check.why")}
      </button>
      <Show when={open()}>
        <ul class="cmp-evidence selectable">
          <For each={f().evidence}>{(e) => <li>{tx(e)}</li>}</For>
          <For each={f().fixes.filter((x) => x.hint)}>
            {(x) => (
              <li class="muted">
                {tx(x.label)}: {tx(x.hint)}
              </li>
            )}
          </For>
          <Show when={f().source}>
            {(s) => (
              <li>
                <button type="button" class="ins-link" onClick={() => openExternal(s())}>
                  {t("check.source")}
                </button>
              </li>
            )}
          </Show>
        </ul>
      </Show>
    </article>
  );
}

function Fold(props: { title: string; children: JSX.Element }) {
  const [open, setOpen] = createSignal(false);
  return (
    <div class="list cmp-list cmp-fold">
      <button type="button" class="ins-problems-head" aria-expanded={open()} onClick={() => setOpen(!open())}>
        <b class="grow truncate">{props.title}</b>
        <Icon name={open() ? "chevron-up" : "chevron-down"} size={17} />
      </button>
      <Show when={open()}>{props.children}</Show>
    </div>
  );
}
