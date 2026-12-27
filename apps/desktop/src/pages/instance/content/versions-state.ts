import { createSignal } from "solid-js";

/** Path of the file whose versions are being chosen. The dialog lives in the page frame. */
export const [versionsOf, openVersions] = createSignal<string>();
