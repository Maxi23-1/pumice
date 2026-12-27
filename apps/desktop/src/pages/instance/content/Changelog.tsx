import { Show } from "solid-js";
import type { Version } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { ErrorNote, Skeleton } from "../../../ui/kit";
import { Rich } from "../../discover/Rich";

/** Words with which authors warn that something will not carry over. */
const BREAKING = /\bbreaking\b|not (?:backwards?|world)[- ]compatible|incompatible with (?:older|previous|existing)|back ?up your (?:world|config)|reset your config|new world (?:is )?(?:required|needed)/i;
export const soundsBreaking = (text: string) => BREAKING.test(text);

export function Changelog(props: { version: Version; onText?: (text: string) => void }) {
  const log = useQuery("content.changelog", () => ({ provider: props.version.provider, projectId: props.version.projectId, versionId: props.version.id }));
  return (
    <div class="ins-changelog">
      <Show when={!log.error()} fallback={<ErrorNote error={log.error()} retry={log.refetch} />}>
        <Show when={log()} fallback={<Skeleton h="60px" />}>
          {(l) => (
            <Show when={l().text.trim()} fallback={<p class="muted">{t("instance.noChangelog")}</p>}>
              <Rich text={l().text} format={l().format} />
            </Show>
          )}
        </Show>
      </Show>
    </div>
  );
}
