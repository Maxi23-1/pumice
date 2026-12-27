// Deleting things that cannot be downloaded again. They go to the system trash; when it does not take
// them, the core deletes nothing and the user decides.
import { ApiError, callRaw } from "../api/client";
import { confirm } from "../ui/kit";
import { t } from "./i18n";

const refused = (e: unknown) => e instanceof ApiError && e.code === "trash_unavailable";

/** Calls a method that deletes something. Undefined when the user kept it after all; the result is in a box because it can be null. */
export async function toTrash<T = unknown>(method: string, params: Record<string, unknown>, sure = askForGood): Promise<{ result: T; permanent: boolean } | undefined> {
  try {
    return { result: (await callRaw(method, params)) as T, permanent: false };
  } catch (e) {
    if (!refused(e)) throw e;
    if (!(await sure())) return undefined;
    return { result: (await callRaw(method, { ...params, permanent: true })) as T, permanent: true };
  }
}

const askForGood = () => confirm({ title: t("shell.trashFullTitle"), body: t("shell.trashFullBody"), confirm: t("shell.deleteForGood"), tone: "danger", icon: "trash-2" });
