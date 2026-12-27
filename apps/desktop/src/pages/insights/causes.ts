// What a crash was, in words. The core stores the rule that explained a crash; its texts are named
// after the cause, and some of them name a mod, which the history does not know.
import { hasKey, t } from "../../lib/i18n";

/** Rules whose text has another name than the rule. */
const NAMES: Record<string, string> = {
  "java-32bit": "java32",
  "fabric-missing-dependency": "missingDependency",
  "wrong-minecraft-version": "wrongMinecraft",
  "fabric-wrong-version": "wrongDependency",
  "mods-break-each-other": "breaks",
  "quilt-error": "quilt",
  "forge-dependency": "missingDependency",
  "forge-wrong-version": "wrongDependency",
  "duplicate-mods": "duplicate",
  "optifine-conflict": "optifine",
  "optifine-fabric": "optifineCode",
  "iris-without-sodium": "irisSodium",
  "mixin-failed": "mixin",
  "mod-startup": "entrypoint",
  "forge-mod-failed": "entrypoint",
  "client-mod-on-server": "wrongSide",
  "concurrent-change": "concurrent",
  "ticking-block-entity": "tickingBlock",
  "manual-crash": "manual",
  "datapack-registry": "registry",
  "path-characters": "path",
  "port-in-use": "port",
  "missing-natives": "natives",
  "gl-too-old": "glOld",
  "gl-unsupported": "glMissing",
  "shader-error": "shader",
  "overlay-crash": "overlay",
  "native-crash": "native",
  "killed-by-user": "killed",
  "exit-access-violation": "exitAv",
  "exit-stack-buffer": "exitDriver",
  "exit-missing-dll": "exitDll",
  "bad-session": "session",
  "server-mods-differ": "serverMods",
};

export function causeOf(rule: string | null | undefined): string {
  if (!rule) return t("insights.causeUnknown");
  const name = NAMES[rule] ?? rule.replace(/-(\w)/g, (_, c: string) => c.toUpperCase());
  for (const key of [`insights.cause_${name}`, `backend.crash.${name}.title`]) if (hasKey(key)) return t(key);
  return t("insights.causeUnknown");
}
