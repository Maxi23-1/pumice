import type { LoaderKind } from "../api/types";
import { t } from "../lib/i18n";

export const LOADERS: { id: LoaderKind; name: string }[] = [
  { id: "fabric", name: "Fabric" },
  { id: "neoforge", name: "NeoForge" },
  { id: "forge", name: "Forge" },
  { id: "quilt", name: "Quilt" },
];

export const loaderName = (k: string | undefined | null): string =>
  LOADERS.find((l) => l.id === k)?.name ?? (k === "optifine" ? "OptiFine" : k ? k : t("shell.vanilla"));
