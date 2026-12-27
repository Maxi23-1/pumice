// What all instances have in common. Kept as one group of everyone, which can be changed later in Tools.
import { createSignal, For, onMount } from "solid-js";
import { t } from "../../lib/i18n";
import { Icon, type IconName, Switch } from "../../ui/kit";
import { raw, type SyncGroup, type SyncItem } from "../tools/api";

const THINGS = {
  controls: { icon: "gamepad-2", options: ["keybinds", "mouse"] },
  sound: { icon: "volume-2", options: ["sound", "chat", "accessibility", "language"] },
  servers: { icon: "server", item: { type: "servers" } },
  video: { icon: "monitor", options: ["video"] },
  resourcePacks: { icon: "paintbrush", item: { type: "resourcePacks", names: [] } },
  shaderPacks: { icon: "sun", item: { type: "shaderPacks", names: [] } },
} as const satisfies Record<string, { icon: IconName; options?: readonly string[]; item?: SyncItem }>;
type Thing = keyof typeof THINGS;
const ALL = Object.keys(THINGS) as Thing[];

const [on, setOn] = createSignal<Thing[]>(["controls", "sound", "servers"]);
let group: string | undefined;

function items(): SyncItem[] {
  const list = on().map((k) => THINGS[k] as { options?: readonly string[]; item?: SyncItem });
  const categories = list.flatMap((x) => x.options ?? []);
  return [...(categories.length ? [{ type: "options", categories, keys: [], except: [] } as SyncItem] : []), ...list.flatMap((x) => (x.item ? [x.item] : []))];
}

/** Called when people go on. Nothing is copied now: it happens when an instance starts. */
export async function saveShare() {
  const list = items();
  if (!list.length) {
    if (group) await raw("sync.delete", { group });
    group = undefined;
  } else if (group) await raw("sync.update", { group, items: list });
  else group = (await raw<SyncGroup>("sync.create", { name: t("onboarding.shareName"), everyone: true, items: list })).id;
}

export function Share() {
  onMount(async () => {
    group ??= (await raw<SyncGroup[]>("sync.groups").catch(() => [])).find((g) => g.everyone)?.id;
  });
  const flip = (k: Thing) => setOn((l) => (l.includes(k) ? l.filter((x) => x !== k) : [...l, k]));
  return (
    <div class="list">
      <For each={ALL}>
        {(k) => (
          <button type="button" class="list-row onb-share" data-hover onClick={() => flip(k)}>
            <Icon name={THINGS[k].icon} size={22} />
            <span class="grow">
              <b>{t(`onboarding.share_${k}`)}</b>
              <span class="muted">{t(`onboarding.share_${k}Hint`)}</span>
            </span>
            <span onClick={(e) => e.stopPropagation()}>
              <Switch checked={on().includes(k)} label={t(`onboarding.share_${k}`)} onChange={() => void flip(k)} />
            </span>
          </button>
        )}
      </For>
    </div>
  );
}
