// The year as one picture to keep or to show to friends. Drawn on a canvas, so that nothing leaves the computer.
import { createEffect, createSignal, Show } from "solid-js";
import { ApiError } from "../../api/client";
import { duration, t } from "../../lib/i18n";
import { BLOCKS } from "../../ui/art";
import { Button, Dialog, Setting, Switch, toast } from "../../ui/kit";
import { download } from "../wardrobe/pixels";
import { hourName, monthName, weekdayName } from "./charts";
import { dayTime, favouriteTime, type Year } from "./data";
import { hours } from "./parts";
import { date } from "../../lib/i18n";
import { paintYear, SKY, type Terrain } from "./terrain";

const W = 1080;
const H = 1350;
/** One pixel of the landscape is three of the picture. */
const SCALE = 3;
const LAND: Omit<Terrain, "night"> = { width: W / SCALE, height: H / SCALE, sea: 270, peak: 17 };

interface Options {
  nameOf: (id: string) => string;
  places: boolean;
  night: boolean;
}

function draw(canvas: HTMLCanvasElement, y: Year, o: Options) {
  const small = Object.assign(document.createElement("canvas"), { width: LAND.width, height: LAND.height });
  paintYear(small.getContext("2d")!, y.weeks, { ...LAND, night: o.night });
  const ctx = canvas.getContext("2d")!;
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(small, 0, 0, W, H);

  const css = getComputedStyle(document.documentElement);
  const face = css.getPropertyValue("--p-font-display") || css.fontFamily;
  const ink = o.night ? "#ffffff" : "#17324a";
  /** Text that shrinks instead of leaving the picture. Returns its width. */
  const text = (s: string, x: number, at: number, size: number, o2: { weight?: number; color?: string; max?: number; right?: boolean } = {}) => {
    const max = o2.max ?? W - x - 72;
    let px = size;
    const font = () => (ctx.font = `${o2.weight ?? 600} ${px}px ${face}`);
    font();
    while (ctx.measureText(s).width > max && px > 18) {
      px -= 2;
      font();
    }
    if (ctx.measureText(s).width > max) {
      while (s.length > 1 && ctx.measureText(`${s}…`).width > max) s = s.slice(0, -1);
      s += "…";
    }
    ctx.fillStyle = o2.color ?? ink;
    ctx.textAlign = o2.right ? "right" : "left";
    ctx.fillText(s, x, at);
    return ctx.measureText(s).width;
  };

  ctx.textBaseline = "alphabetic";
  text(t("insights.recapTitle"), 72, 112, 36, { weight: 600 });
  text(String(y.year), 66, 252, 152, { weight: 780 });
  text(t("insights.recapTime", { time: hours(y.secs) }), 72, 330, 54, { weight: 700 });
  text(t("insights.heroSub", { days: t("insights.days", { count: y.days.size }), sessions: t("insights.sessionCount", { count: y.sessions }) }), 72, 384, 32, { weight: 500 });

  // Below the ground: the details, on the dark stone.
  const pale = "rgba(255,255,255,0.68)";
  const top = 930;
  ctx.fillStyle = "rgba(20,21,26,0.62)";
  ctx.fillRect(0, top - 42, W, H - top + 42);
  text(t("insights.mostPlayed"), 72, top + 22, 28, { color: pale });
  const three = y.instances.slice(0, 3);
  three.forEach((r, i) => {
    const at = top + 84 + i * 68;
    const w = text(duration(r.secs), 520, at, 30, { color: "#ffffff", weight: 500, right: true });
    text(o.nameOf(r.id), 72, at, 36, { color: "#ffffff", weight: 680, max: 448 - w - 24 });
    ctx.fillStyle = "rgba(255,255,255,0.16)";
    ctx.fillRect(72, at + 14, 448, 8);
    ctx.fillStyle = BLOCKS.meadow!.top[i % 2]!;
    ctx.fillRect(72, at + 14, Math.max(8, (448 * r.secs) / three[0]!.secs), 8);
  });

  const facts: [string, string][] = [];
  if (y.streak) facts.push([t("insights.longestStreak"), t("insights.days", { count: y.streak.days })]);
  if (y.busiest) facts.push([t("insights.busiestDay"), `${date(dayTime(y.busiest.day))}, ${duration(y.busiest.secs)}`]);
  if (y.month) facts.push([t("insights.busiestMonth"), monthName(y.month.month)]);
  const place = y.worlds[0] && (!y.servers[0] || y.worlds[0].secs >= y.servers[0].secs) ? y.worlds[0] : y.servers[0];
  if (o.places && place) facts.push([t("insights.favouritePlace"), place.id]);
  else facts.push([t("insights.favouriteTime"), t(`insights.time_of_${favouriteTime(y.hours)}`, { day: weekdayName(y.weekdays.indexOf(Math.max(...y.weekdays))), hour: hourName(y.hours.indexOf(Math.max(...y.hours))) })]);
  facts.slice(0, 4).forEach(([label, value], i) => {
    const at = top + 14 + i * 88;
    text(label, 600, at, 26, { color: pale });
    text(value, 600, at + 39, 36, { color: "#ffffff", weight: 680 });
  });
  text(t("insights.recapFooter"), 72, H - 52, 26, { color: pale, weight: 500 });
}

const toBlob = (c: HTMLCanvasElement) => new Promise<Blob>((resolve, reject) => c.toBlob((b) => (b ? resolve(b) : reject(new Error("No picture"))), "image/png"));

export function RecapDialog(props: { year: Year; nameOf: (id: string) => string; onClose: () => void }) {
  let canvas!: HTMLCanvasElement;
  const [places, setPlaces] = createSignal(false);
  const [night, setNight] = createSignal(document.documentElement.dataset.mode === "dark");
  createEffect(() => {
    const o = { nameOf: props.nameOf, places: places(), night: night() };
    const y = props.year;
    draw(canvas, y, o);
    // A font that was not used yet needs a moment.
    void document.fonts.ready.then(() => draw(canvas, y, o));
  });
  const copy = async () => {
    await navigator.clipboard.write([new ClipboardItem({ "image/png": toBlob(canvas) })]).catch(() => {
      throw new ApiError({ code: "denied", message: t("insights.copyFailed") });
    });
    toast({ tone: "ok", title: t("insights.copied") });
  };
  return (
    <Dialog
      open
      width={760}
      title={t("insights.recap")}
      onClose={props.onClose}
      footer={
        <>
          <Button icon="copy" onClick={copy}>
            {t("insights.copyPicture")}
          </Button>
          <Button tone="primary" icon="download" onClick={async () => download(await toBlob(canvas), `pumice-${props.year.year}.png`, "image/png")}>
            {t("insights.savePicture")}
          </Button>
        </>
      }
    >
      <div class="in-recap">
        <canvas ref={canvas} width={W} height={H} style={{ background: SKY.night[0] }} role="img" aria-label={t("insights.recapLabel", { year: String(props.year.year), time: hours(props.year.secs) })} />
        <div class="col">
          <p>{t("insights.recapBody")}</p>
          <Setting title={t("insights.recapNight")}>
            <Switch checked={night()} onChange={setNight} label={t("insights.recapNight")} />
          </Setting>
          <Show when={props.year.worlds.length || props.year.servers.length}>
            <Setting title={t("insights.recapPlaces")} hint={t("insights.recapPlacesHint")}>
              <Switch checked={places()} onChange={setPlaces} label={t("insights.recapPlaces")} />
            </Setting>
          </Show>
        </div>
      </div>
    </Dialog>
  );
}
