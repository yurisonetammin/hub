import type { AccountQuotaView } from "../../types";

export function suppressSharedQuotas(accounts: AccountQuotaView[]): AccountQuotaView[] {
  const ids = new Set<string>();
  return accounts.filter((account) => {
    if (!account.id) return true;
    if (ids.has(account.id)) return false;
    ids.add(account.id);
    return true;
  });
}
