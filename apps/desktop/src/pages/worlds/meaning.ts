// What the numbers mean, for people who do not have the wiki open.
import { dateTime, duration, hasKey, num, t } from "../../lib/i18n";
import { type Node, pathOf } from "./doc";
import { dimensionName, MODES } from "./shared";
import { clock } from "./World";

const uuid = (parts: string[]) => {
  const h = parts.map((p) => (Number(p) >>> 0).toString(16).padStart(8, "0")).join("");
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
};

export function meaning(n: Node): string | undefined {
  const name = n.name ?? "";
  const v = Number(n.value);
  switch (n.kind) {
    case "int_array": {
      const m = n.preview.match(/^\[I;\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+)\]$/);
      return m && /uuid/i.test(name) ? uuid(m.slice(1)) : undefined;
    }
    case "long":
      if (name === "LastPlayed" && v > 1e12) return dateTime(v);
      if (name === "DayTime" || name === "total_ticks") return t("worlds.nbtDay", { day: num(Math.floor(v / 24000) + 1), time: clock(v) });
      if (name === "Time" || name === "InhabitedTime") return t("worlds.playedFor", { time: duration(v / 20) });
      return undefined;
    case "int":
      if (name === "GameType" || name === "playerGameType") return MODES[v] && t(`worlds.mode_${MODES[v]}`);
      if (/^(rain|thunder|clearWeather)Time$/.test(name)) return duration(v / 20);
      return undefined;
    case "float":
      return name === "Health" ? t("worlds.hearts", { n: num(v / 2, 1) }) : undefined;
    case "string":
      return /dimension/i.test(name) && n.value.includes(":") ? dimensionName(n.value) : undefined;
  }
  return undefined;
}

/** A sentence about a well-known tag. Only near the top of level.dat and of a player, where names are reliable. */
export function about(n: Node): string | undefined {
  if (!n.name || !n.parent || pathOf(n).split(".").length > 4) return undefined;
  if (/^Spawn[XYZ]$/.test(n.name) && n.parent.name !== "Data") return undefined;
  const key = `worlds.nbt.${n.name}`;
  return hasKey(key) ? t(key) : undefined;
}

/** Yes or no questions are stored as the numbers 1 and 0. These are not such questions. */
const COUNTS = /^(slot|count|color|difficulty|gametype|air|fuel|.*level|.*count|.*time|.*type|x|y|z)$/i;
export const isSwitch = (n: Node) => n.kind === "byte" && (n.value === "0" || n.value === "1") && !!n.name && !COUNTS.test(n.name);
