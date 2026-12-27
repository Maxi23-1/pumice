// Opens the create dialog. The dialog itself is a chunk of its own.
import { lazy, Suspense } from "solid-js";
import { openDialog } from "../../worlds/shared";

export type Purpose = "friends" | "plugins" | "modded" | "world" | "plain";
const CreateDialog = lazy(() => import("./CreateDialog"));

export const createServer = (purpose?: Purpose) =>
  openDialog((close) => (
    <Suspense>
      <CreateDialog purpose={purpose} close={close} />
    </Suspense>
  ));
