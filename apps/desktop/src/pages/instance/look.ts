import type { Instance } from "../../api/types";
import { defaultBlock } from "../../ui/art";

export const blockOf = (i: Pick<Instance, "id" | "look">) => (i.look?.icon?.startsWith("block:") ? i.look.icon.slice(6) : defaultBlock(i.id));
