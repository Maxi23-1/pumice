import { t } from "../../../lib/i18n";
import { Group } from "../../settings/parts";
import { Shared as Groups } from "../Shared";

export default function Shared() {
  return (
    <Group title={t("instance.sharedTitle")} hint={t("instance.sharedHint")} bare>
      <Groups />
    </Group>
  );
}
