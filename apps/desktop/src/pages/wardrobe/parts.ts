// Names and bits of the outer layer, shared by the page and its dialogs.
import { ApiError, type Method, type Params } from "../../api/client";
import type { Layers } from "../../api/types";
import { runTask } from "../../lib/state";
import { PARTS } from "./model";

export type OuterPart = keyof Layers;
/** In the order people read a body, with the part of the model that each one covers. */
export const OUTER: { id: OuterPart; on: (typeof PARTS)[number] }[] = [
  { id: "hat", on: "head" },
  { id: "jacket", on: "body" },
  { id: "leftSleeve", on: "leftArm" },
  { id: "rightSleeve", on: "rightArm" },
  { id: "leftPants", on: "leftLeg" },
  { id: "rightPants", on: "rightLeg" },
];
export const ALL_PARTS = 0xfff;
export const bitOf = (p: OuterPart) => 1 << (6 + PARTS.indexOf(OUTER.find((o) => o.id === p)!.on));
export const layersOf = (mask: number): Layers => Object.fromEntries(OUTER.map((o) => [o.id, !!(mask & bitOf(o.id))]));

/** `runTask` whose failures carry the message and advice of the core. */
export const run = <M extends Method>(method: M, params: Params<M>) =>
  runTask(method, params).catch((e) => {
    throw e instanceof Error ? e : new ApiError(e);
  });
