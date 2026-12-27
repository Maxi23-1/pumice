import { expect, test } from "vitest";
import type { Finding } from "../../../api/types";
import { layout } from "./layout";

const pair = (a: string, b: string) => ({ certainty: "probably", mods: [a, b].map((n) => ({ path: n, name: n })) }) as unknown as Finding;

test("mods that clash stand on opposite sides", () => {
  const g = layout([pair("iris", "sodium"), pair("iris", "canvas"), pair("iris", "optifine")]);
  const x = new Map(g.nodes.map((n) => [n.name, n.x]));
  expect(g.nodes).toHaveLength(4);
  expect(g.lines).toHaveLength(3);
  for (const other of ["sodium", "canvas", "optifine"]) expect(x.get(other)).not.toBe(x.get("iris"));
});

test("findings about one mod or about many are not part of the picture", () => {
  const alone = { certainty: "will_crash", mods: [{ path: "a", name: "a" }] } as unknown as Finding;
  expect(layout([alone]).lines).toHaveLength(0);
});
