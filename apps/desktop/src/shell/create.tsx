// The "new instance" dialog. The heavy part is a separate chunk, loaded on first use.
import { createSignal, lazy, Show, Suspense } from "solid-js";

export type CreateTab = "new" | "modpack" | "import";
const [state, setState] = createSignal<{ tab: CreateTab; seed?: Record<string, string> }>();

export const openCreate = (tab: CreateTab = "new", seed?: Record<string, string>) => void setState({ tab, seed });
export const closeCreate = () => setState();

const CreateDialog = lazy(() => import("./CreateDialog"));

export const CreateHost = () => (
  <Show when={state()} keyed>
    {(s) => (
      <Suspense>
        <CreateDialog tab={s.tab} seed={s.seed} onClose={closeCreate} />
      </Suspense>
    )}
  </Show>
);
