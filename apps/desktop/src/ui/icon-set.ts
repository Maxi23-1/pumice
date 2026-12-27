import { createSignal } from "solid-js";

/** Lets a style replace the drawings of the icons: returns the markup for a name, or nothing. */
export const [iconSet, setIconSet] = createSignal<((name: string) => string | undefined) | undefined>();
