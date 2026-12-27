import { For } from "solid-js";
import type { Result } from "../../../api/client";
import { bytes, t } from "../../../lib/i18n";
import "./storage.css";

export type Areas = Result<"app.storage">;

/** What the player sees: the many folders of the core, grouped by what they are for. */
export const PARTS = [
  { id: "instances", ids: ["instances"] },
  { id: "store", ids: ["store"] },
  { id: "game", ids: ["assets", "libraries", "versions"] },
  { id: "java", ids: ["java"] },
  { id: "servers", ids: ["servers"] },
  { id: "backups", ids: ["backups"] },
  { id: "cache", ids: ["cache"] },
] as const;
export type PartId = (typeof PARTS)[number]["id"];

export const sizes = (areas: Areas) => PARTS.map((p) => ({ id: p.id, bytes: areas.filter((a) => (p.ids as readonly string[]).includes(a.id)).reduce((n, a) => n + a.bytes, 0) }));

export const StorageBar = (props: { areas: Areas; big?: boolean }) => (
  <span
    class="ts-bar"
    data-big={props.big ? "" : undefined}
    role="img"
    aria-label={sizes(props.areas)
      .filter((p) => p.bytes)
      .map((p) => `${t(`tools.storage.area_${p.id}`)}: ${bytes(p.bytes)}`)
      .join(", ")}
  >
    <For each={sizes(props.areas).filter((p) => p.bytes)}>{(p) => <i data-area={p.id} style={{ "flex-grow": p.bytes }} />}</For>
  </span>
);
