import type { AgentKind, HudSnapshot } from "../../types";

export interface ActiveAgentView {
  agent: AgentKind;
  instance_count: number;
  epoch: number;
  confirmed?: boolean;
}

/** Icons follow open products only. An empty filter intersection stays empty. */
export function openedProductIcons(snapshot: HudSnapshot, agentFilter: AgentKind[] = []): AgentKind[] {
  const live = (snapshot.active_agents ?? []).filter((row) => row.confirmed !== false && row.instance_count > 0);
  const picked = agentFilter.length > 0 ? live.filter((row) => agentFilter.includes(row.agent)) : live;
  const order = snapshot.config?.agent_order ?? [];
  const rank = (agent: AgentKind) => {
    const index = order.indexOf(agent);
    return index >= 0 ? index : order.length;
  };
  const unique: AgentKind[] = [];
  for (const row of picked) {
    if (!unique.includes(row.agent)) unique.push(row.agent);
  }
  unique.sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
  return unique;
}

/** Settings and history can still name products that are not open. */
export function knownAgents(snapshot: HudSnapshot): AgentKind[] {
  const found: AgentKind[] = [];
  const add = (agent: AgentKind) => {
    if (!found.includes(agent)) found.push(agent);
  };
  for (const account of snapshot.accounts ?? []) add(account.agent);
  for (const session of snapshot.sessions ?? []) add(session.agent);
  for (const agent of (snapshot.config?.agent_order ?? []) as AgentKind[]) add(agent);
  return found;
}
