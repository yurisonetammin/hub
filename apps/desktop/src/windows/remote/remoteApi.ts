import { workbenchAction } from "../workspace/workspaceApi";

export const remote = <T,>(kind: string, fields: Record<string, unknown> = {}) =>
  workbenchAction<T>({kind: "remote", action: {kind, ...fields}});

export type Run = (task: () => Promise<unknown>) => Promise<void>;
