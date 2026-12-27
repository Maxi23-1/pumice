// The year told from the top: how much, when, what and where. And only then what needs a look.
import { createMemo, createSignal, For, Show } from "solid-js";
import { date, dateTime, duration, num, percent, t } from "../../lib/i18n";
import { navigate, setQuery } from "../../lib/router";
import { instanceById } from "../../lib/state";
import { Button, Icon, type IconName, Segmented } from "../../ui/kit";
import { Calendar, Columns, hourName, monthName, weekdayName, YearLand } from "./charts";
import { currentStreak, dayTime, favouriteTime, type Rank, type Run, type Year } from "./data";
import { changesOf, effect, hours, type useTrends, Who } from "./parts";

export function Overview(props: { runs: Run[]; year: Year; trends: ReturnType<typeof useTrends>; nameOf: (id: string) => string; onSession: (r: Run) => void }) {
  const y = () => props.year;
  const night = document.documentElement.dataset.mode === "dark";
  const past = () => (y().now === undefined ? 365 : Math.round((Date.now() - dayTime(`${y().year}-01-01`)) / 86_400_000) + 1);
  const streak = createMemo(() => currentStreak(props.runs));

  const looks = createMemo(() => {
    const out: { icon: IconName; id: string; text: string; go: () => void }[] = [];
    for (const [id, x] of Object.entries(props.trends.all())) {
      const c = changesOf(x)[0];
      const worst = c?.effects.filter((e) => e.worse).sort((a, b) => Math.abs(b.r.changePct) - Math.abs(a.r.changePct))[0];
      if (c && worst)
        out.push({
          icon: "trending-down",
          id,
          text: t("insights.lookTrend", { name: props.nameOf(id), effect: effect(worst.metric, worst.r.changePct), day: date(c.at) }),
          go: () => setQuery({ tab: "performance", instance: id }),
        });
    }
    const since = Date.now() - 30 * 86_400_000;
    const crashes = new Map<string, number>();
    for (const r of props.runs) if (r.crashed && r.startedAt > since) crashes.set(r.instance, (crashes.get(r.instance) ?? 0) + 1);
    for (const [id, count] of crashes)
      if (count > 1 && instanceById(id)) out.push({ icon: "bug", id, text: t("insights.lookCrash", { name: props.nameOf(id), count }), go: () => setQuery({ tab: "crashes", instance: id }) });
    return out.slice(0, 4);
  });

  return (
    <Show when={y().secs > 0} fallback={<p class="muted">{t("insights.nothingIn", { year: String(y().year) })}</p>}>
      <section class="in-hero" data-night={night ? "" : undefined}>
        <div>
          <h2>{t(y().now === undefined ? "insights.heroPast" : "insights.hero", { time: hours(y().secs), year: String(y().year) })}</h2>
          <p>
            {t("insights.heroSub", { days: t("insights.days", { count: y().days.size }), sessions: t("insights.sessionCount", { count: y().sessions }) })}
            <Show when={y().month}>{(m) => ` ${t("insights.heroMonth", { month: monthName(m().month) })}`}</Show>
          </p>
        </div>
        <YearLand year={y()} night={night} />
      </section>

      <Show when={y().now !== undefined && looks().length}>
        <section class="in-looks">
          <For each={looks()}>
            {(l) => (
              <button type="button" class="in-look" onClick={l.go}>
                <Who id={l.id} size={34} />
                <span class="grow">{l.text}</span>
                <Icon name="chevron-right" />
              </button>
            )}
          </For>
        </section>
      </Show>

      <section class="section">
        <header>
          <h2>{t("insights.everyDay")}</h2>
        </header>
        <div class="card in-pad">
          <Calendar year={y()} onPick={(day) => setQuery({ tab: "sessions", day, instance: null })} />
          <dl class="in-facts">
            <Fact label={t("insights.daysPlayed")} value={t("insights.daysOf", { n: num(y().days.size), total: num(past()) })} note={percent(y().days.size / past())} />
            <Show when={y().streak}>
              {(s) => (
                <Fact
                  label={t("insights.longestStreak")}
                  value={t("insights.days", { count: s().days })}
                  note={streak() > 1 && y().now !== undefined ? t("insights.nowStreak", { count: streak() }) : s().days > 1 ? t("insights.fromTo", { from: date(dayTime(s().from)), to: date(dayTime(s().to)) }) : date(dayTime(s().from))}
                />
              )}
            </Show>
            <Show when={y().busiest}>{(b) => <Fact label={t("insights.busiestDay")} value={duration(b().secs)} note={date(dayTime(b().day))} onClick={() => setQuery({ tab: "sessions", day: b().day, instance: null })} />}</Show>
            <Show when={y().longest}>{(r) => <Fact label={t("insights.longestSession")} value={duration(r().activeSecs)} note={`${props.nameOf(r().instance)}, ${dateTime(r().startedAt)}`} onClick={() => props.onSession(r())} />}</Show>
          </dl>
        </div>
      </section>

      <div class="in-two">
        <section class="section">
          <header>
            <h2>{t("insights.mostPlayed")}</h2>
          </header>
          <Ranking items={y().instances} name={props.nameOf} onPick={(r) => (instanceById(r.id) ? () => navigate(`/instance/${encodeURIComponent(r.id)}`) : undefined)} />
        </section>
        <Places year={y()} nameOf={props.nameOf} />
      </div>

      <section class="section">
        <header>
          <h2>{t("insights.whenYouPlay")}</h2>
        </header>
        <div class="card in-pad">
          <p class="in-say">{t(`insights.habit_${favouriteTime(y().hours)}`, { day: weekdayName(y().weekdays.indexOf(Math.max(...y().weekdays))) })}</p>
          <div class="in-habits">
            <Columns values={y().hours} name={(h) => t("insights.hourSpan", { from: hourName(h), to: hourName((h + 1) % 24) })} tick={(h) => (h % 6 ? undefined : hourName(h))} label={t("insights.byHour")} />
            <Columns values={y().weekdays} name={(d) => weekdayName(d)} tick={(d, room) => weekdayName(d, room < 44 ? "narrow" : "short")} label={t("insights.byWeekday")} />
          </div>
        </div>
      </section>
    </Show>
  );
}

function Fact(props: { label: string; value: string; note?: string; onClick?: () => void }) {
  return (
    <div>
      <dt>{props.label}</dt>
      <dd>
        <b>{props.value}</b>
        <Show when={props.onClick} fallback={<span class="muted">{props.note}</span>}>
          <button type="button" class="in-link" onClick={props.onClick}>
            {props.note}
          </button>
        </Show>
      </dd>
    </div>
  );
}

function Ranking(props: { items: Rank[]; name: (id: string) => string; note?: (r: Rank) => string; onPick?: (r: Rank) => (() => void) | undefined }) {
  const [all, setAll] = createSignal(false);
  const max = () => props.items[0]?.secs ?? 1;
  return (
    <div class="card in-rank">
      <For each={all() ? props.items : props.items.slice(0, 5)}>
        {(r) => {
          const go = props.onPick?.(r);
          const Row = () => (
            <>
              <Who id={r.instance} size={34} />
              <span class="grow">
                <span class="in-rank-line">
                  <b class="truncate">{props.name(r.id)}</b>
                  <span class="num">{duration(r.secs)}</span>
                </span>
                <span class="in-bar">
                  <i style={{ transform: `scaleX(${r.secs / max()})` }} />
                </span>
                <span class="muted">{props.note?.(r) ?? t("insights.sessionCount", { count: r.count })}</span>
              </span>
            </>
          );
          return go ? (
            <button type="button" onClick={go}>
              <Row />
            </button>
          ) : (
            <div>
              <Row />
            </div>
          );
        }}
      </For>
      <Show when={props.items.length > 5 && !all()}>
        <Button size="s" tone="ghost" onClick={() => void setAll(true)}>
          {t("insights.showAll", { n: num(props.items.length) })}
        </Button>
      </Show>
    </div>
  );
}

function Places(props: { year: Year; nameOf: (id: string) => string }) {
  const [kind, setKind] = createSignal<"worlds" | "servers">(props.year.worlds.length || !props.year.servers.length ? "worlds" : "servers");
  const list = () => props.year[kind()];
  return (
    <section class="section">
      <header>
        <h2 class="grow">{t("insights.places")}</h2>
        <Segmented
          label={t("insights.places")}
          value={kind()}
          onChange={setKind}
          options={[
            { value: "worlds", label: t("shell.nav_worlds") },
            { value: "servers", label: t("shell.nav_servers") },
          ]}
        />
      </header>
      <Show when={list().length} fallback={<div class="card in-pad muted">{t(`insights.no_${kind()}`)}</div>}>
        <Show when={kind()} keyed>
          <Ranking items={list()} name={(id) => id} note={(r) => `${props.nameOf(r.instance)} · ${t("insights.visits", { count: r.count })}`} />
        </Show>
      </Show>
    </section>
  );
}
