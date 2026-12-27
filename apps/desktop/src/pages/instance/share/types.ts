// What the pack tasks produce. The generated types only name the task itself.
import type { Keep, LeftOut } from "../../../api/types";

export interface ExportResult {
  path: string;
  size: number;
  referenced: number;
  embedded: { path: string; name: string; licence: string | null }[];
  leftOut: LeftOut[];
}

export interface PackChanges {
  fromVersion: string | null;
  toVersion: string | null;
  added: string[];
  updated: { path: string; from: string }[];
  removed: string[];
  kept: string[];
  conflicts: { path: string; kind: "both_changed" | "removed_but_changed" | "deleted_by_you" | "replaced_by_you" | "already_there"; kept: Keep; mine: string | null }[];
  needsManual: { path: string; name: string }[];
}
