import { For } from "solid-js";
import { t } from "../../lib/i18n";
import { ui } from "../../lib/state";
import { Block, BLOCK_NAMES, Logo } from "../../ui/art";
import { Icon, type IconName } from "../../ui/kit";
import { Landscape } from "../../ui/landscape";

/** A live miniature of the launcher that follows every choice made in the first steps. */
export function MiniApp() {
  const icons: IconName[] = ["house", "compass", "globe", "server", "shirt", "image"];
  return (
    <div class="mini" data-dock={ui().dock.side}>
      <div class="mini-bar">
        <Logo size={16} />
        <span />
      </div>
      <div class="mini-dock">
        <For each={icons}>
          {(n, i) => (
            <span data-on={i() === 0 ? "" : undefined}>
              <Icon name={n} size={15} />
            </span>
          )}
        </For>
      </div>
      <div class="mini-main">
        <div class="mini-hero">
          <Landscape seed="onboarding" block="meadow" night={ui().mode !== "light"} />
          <div>
            <b>Skyblock</b>
            <span class="btn" data-tone="primary" data-size="s">
              <Icon name="play" />
              {t("common.play")}
            </span>
          </div>
        </div>
        <div class="mini-grid">
          <For each={[...BLOCK_NAMES.slice(1), BLOCK_NAMES[0]!]}>
            {(b) => (
              <div class="mini-card">
                <Block name={b} size={30} />
                <i />
                <i />
              </div>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
