// How the kinds of findings and fixes look.
import type { CompatFix, Finding } from "../../../api/types";
import type { IconName, Status } from "../../../ui/kit";

export const TONES: Record<Finding["certainty"], Status> = { will_crash: "danger", probably: "warn", may_misbehave: "warn", information: "info" };
export const ICONS: Record<Finding["certainty"], IconName> = { will_crash: "circle-alert", probably: "triangle-alert", may_misbehave: "circle-help", information: "info" };
export const FIX_ICONS: Record<CompatFix["kind"], IconName> = { fit: "wand-sparkles", install: "download", enable: "power", disable: "power", setting: "settings-2", download: "refresh-cw" };
