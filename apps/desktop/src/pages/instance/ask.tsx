// A question with more than two answers, and room for details.
import { createSignal, For, type JSX, Show } from "solid-js";
import { t } from "../../lib/i18n";
import { Button, Dialog, type IconName, type Tone } from "../../ui/kit";

interface Ask {
  title: string;
  body: () => JSX.Element;
  answers: { id: string; label: string | (() => string); tone?: Tone; icon?: IconName }[];
  resolve: (id: string | undefined) => void;
}
const [state, setState] = createSignal<Ask>();

/** Resolves to the id of the chosen answer, or undefined when closed. */
export const ask = (o: Omit<Ask, "resolve">): Promise<string | undefined> => new Promise((resolve) => setState({ ...o, resolve }));

export function AskHost() {
  const done = (id?: string) => {
    state()?.resolve(id);
    setState();
  };
  return (
    <Show when={state()} keyed>
      {(s) => (
        <Dialog
          open
          width={500}
          title={s.title}
          onClose={() => done()}
          footer={
            <>
              <Button onClick={() => done()}>{t("common.cancel")}</Button>
              <For each={s.answers}>
                {(a) => (
                  <Button tone={a.tone} icon={a.icon} onClick={() => done(a.id)}>
                    {typeof a.label === "function" ? a.label() : a.label}
                  </Button>
                )}
              </For>
            </>
          }
        >
          {s.body()}
        </Dialog>
      )}
    </Show>
  );
}
