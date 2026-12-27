import { lazy, Show, Suspense } from "solid-js";
import { t } from "../../lib/i18n";
import { Skeleton } from "../../ui/kit";
import { useInst } from "./data";
import { Section } from "./parts";
import { WorldsNote } from "./rust/Notes";
import { isRust } from "./rust/tabs";

const WorldList = lazy(() => import("../worlds/WorldList").then((m) => ({ default: m.WorldList })));
const ServerList = lazy(() => import("../servers/ServerList").then((m) => ({ default: m.ServerList })));

const Wait = () => <Skeleton h="180px" r="18px" />;

export default function Worlds() {
  const d = useInst();
  return (
    <>
      <Show when={isRust(d)}>
        <WorldsNote />
      </Show>
      <Section title={t("instance.worldsTab")}>
        <Suspense fallback={<Wait />}>
          <WorldList instance={d.id} />
        </Suspense>
      </Section>
      <Section title={t("instance.serversTab")}>
        <Suspense fallback={<Wait />}>
          <ServerList instance={d.id} />
        </Suspense>
      </Section>
    </>
  );
}
