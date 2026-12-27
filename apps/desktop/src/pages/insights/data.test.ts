import { describe, expect, it } from "vitest";
import { currentStreak, dayKey, favouriteTime, hoursOf, median, type Run, streaks, weekOf, yearOf } from "./data";

const run = (at: string, secs: number, o: Partial<Run> = {}): Run => ({
  session: at, instance: "a", startedAt: new Date(at).getTime(), endedAt: new Date(at).getTime() + secs * 1000, activeSecs: secs, modCount: 0, contentHash: "", mcVersion: "1.21", loader: "", visits: [], ...o,
});

describe("a year from sessions", () => {
  it("cuts sessions at full hours and loses nothing", () => {
    const parts = [...hoursOf(run("2026-05-03T22:40:00", 5400))];
    expect(parts.map((p) => p.secs)).toEqual([1200, 3600, 600]);
    expect([...hoursOf(run("2026-05-03T22:40:00", 0))]).toEqual([]);
  });

  it("shares a session at midnight between both days and both years", () => {
    const night = run("2025-12-31T23:30:00", 3600);
    expect(yearOf([night], 2025).days.get("2025-12-31")).toBe(1800);
    const y = yearOf([night], 2026);
    expect(y.days.get("2026-01-01")).toBe(1800);
    expect(y.secs).toBe(1800);
    // It started in the old year, so it is counted as a session there.
    expect(y.sessions).toBe(0);
  });

  it("adds up in every view", () => {
    const runs = Array.from({ length: 200 }, (_, i) => run(dayKey(new Date(2026, 0, 1 + ((i * 37) % 360)).getTime()) + "T21:15:00", 600 + i * 40, { instance: "abc"[i % 3]! }));
    const y = yearOf(runs, 2026, new Date("2026-12-27T10:00:00").getTime());
    const sum = (v: number[]) => v.reduce((a, b) => a + b, 0);
    for (const v of [y.weeks, y.hours, y.weekdays, [...y.days.values()], y.instances.map((i) => i.secs)]) expect(sum(v)).toBeCloseTo(y.secs, 3);
    expect(y.now).toBe(weekOf("2026-12-27"));
    expect(yearOf(runs, 2026, new Date("2027-01-02").getTime()).now).toBeUndefined();
  });

  it("finds columns of the calendar", () => {
    // 2026 starts on a Thursday, so the first column has four days.
    expect(["2026-01-01", "2026-01-04", "2026-01-05", "2026-12-31"].map(weekOf)).toEqual([0, 0, 1, 52]);
  });

  it("ranks places by time and remembers their instance", () => {
    const at = new Date("2026-05-03T10:00:00").getTime();
    const v = (name: string, from: number, to: number | null, kind = "world") => ({ kind, name, startedAt: at + from * 1000, endedAt: to === null ? null : at + to * 1000 });
    const y = yearOf([run("2026-05-03T10:00:00", 1000, { visits: [v("Home", 0, 300), v("Mine", 300, 1000)] }), run("2026-05-03T10:00:00", 1000, { instance: "b", visits: [v("Home", 0, null), v("play.example", 0, 10, "server")] })], 2026);
    expect(y.worlds.map((w) => [w.id, w.secs, w.count, w.instance])).toEqual([["Home", 1300, 2, "b"], ["Mine", 700, 1, "a"]]);
    expect(y.servers).toHaveLength(1);
  });
});

describe("streaks and habits", () => {
  it("counts days in a row across months", () => {
    expect(streaks(["2026-03-01", "2026-02-28", "2026-02-27", "2026-04-02"])[0]).toEqual({ days: 3, from: "2026-02-27", to: "2026-03-01" });
    expect(streaks([])).toEqual([]);
  });
  it("keeps a streak alive until the end of the next day", () => {
    const runs = [run("2026-12-24T20:00:00", 60), run("2026-12-25T20:00:00", 60)];
    expect(currentStreak(runs, new Date("2026-12-25T23:00:00").getTime())).toBe(2);
    expect(currentStreak(runs, new Date("2026-12-26T09:00:00").getTime())).toBe(2);
    expect(currentStreak(runs, new Date("2026-12-27T09:00:00").getTime())).toBe(0);
  });
  it("knows the part of the day and the middle value", () => {
    const hours = Array<number>(24).fill(1);
    hours[1] = 50;
    expect(favouriteTime(hours)).toBe("night");
    expect([median([]), median([3]), median([4, 1, 2, 3])]).toEqual([0, 3, 2.5]);
  });
});
