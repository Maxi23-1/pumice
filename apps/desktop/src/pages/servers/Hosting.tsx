import { t } from "../../lib/i18n";
import { Empty } from "../../ui/kit";

export default function Hosting() {
  return <Empty icon="server-cog" title={t("servers.hostingTitle")} />;
}
