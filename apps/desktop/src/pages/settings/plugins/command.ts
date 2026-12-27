import { call } from "../../../api/client";
import { toast, toastError } from "../../../ui/kit";

/** Run a command and show its answer when it is something a person can read. */
export async function runCommand(id: string, command: string, title: string) {
  try {
    const { result } = await call("plugins.runCommand", { id, command });
    const body =
      typeof result === "string" || typeof result === "number"
        ? String(result)
        : result && typeof result === "object" && !Array.isArray(result)
          ? Object.entries(result)
              .filter(([, v]) => typeof v === "string" || typeof v === "number")
              .slice(0, 4)
              .map(([k, v]) => `${k}: ${v}`)
              .join(", ")
          : undefined;
    toast({ tone: "ok", title, body: body || undefined });
  } catch (e) {
    toastError(e);
  }
}
