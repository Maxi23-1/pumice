import { t } from "../../lib/i18n";
import { AccountsPanel } from "../../shell/AccountsPanel";
import { Group } from "./parts";

export default function Accounts() {
  return (
    <Group title={t("shell.set_accounts")} hint={t("settings.accountsHint")} bare>
      <AccountsPanel />
    </Group>
  );
}
