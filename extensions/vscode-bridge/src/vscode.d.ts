declare module "vscode" {
  export interface Disposable {
    dispose(): unknown;
  }

  export interface ExtensionContext {
    subscriptions: Disposable[];
  }

  export interface WorkspaceFolder {
    name: string;
    uri: { fsPath: string };
  }

  export interface Extension<T = unknown> {
    id: string;
    isActive: boolean;
    exports: T;
    activate(): Thenable<T>;
  }

  export namespace workspace {
    export const workspaceFolders: readonly WorkspaceFolder[] | undefined;
    export const name: string | undefined;
  }

  export namespace extensions {
    export function getExtension<T = unknown>(extensionId: string): Extension<T> | undefined;
  }

  export namespace commands {
    export function registerCommand(
      command: string,
      callback: (...args: unknown[]) => unknown,
    ): Disposable;
  }

  export namespace window {
    export function showInformationMessage(message: string): Thenable<string | undefined>;
    export function createOutputChannel(name: string): {
      appendLine(value: string): void;
      dispose(): void;
    };
  }
}

declare namespace NodeJS {
  interface Timeout {}
}

declare const process: {
  pid: number;
  env: Record<string, string | undefined>;
};

declare function setInterval(cb: () => void, ms?: number): NodeJS.Timeout;
declare function clearInterval(timer: NodeJS.Timeout): void;

declare module "node:fs" {
  export function statSync(path: string): { size: number };
  export function readFileSync(path: string, encoding: "utf8"): string;
  export function mkdirSync(path: string, options?: { recursive?: boolean; mode?: number }): void;
  export function writeFileSync(path: string, data: string, options?: { mode?: number }): void;
  export function renameSync(oldPath: string, newPath: string): void;
  export function unlinkSync(path: string): void;
  export function readdirSync(path: string): string[];
  export function openSync(path: string, flags: string, mode?: number): number;
  export function closeSync(fd: number): void;
}

declare module "node:path" {
  export function join(...paths: string[]): string;
  export function dirname(p: string): string;
  export function basename(p: string): string;
}

declare module "node:os" {
  export function homedir(): string;
}

declare module "node:crypto" {
  export function randomUUID(): string;
  export function createHash(algorithm: string): {
    update(data: string): { digest(encoding: "hex"): string };
  };
}
