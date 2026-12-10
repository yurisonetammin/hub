"use strict";
var __createBinding = (this && this.__createBinding) || (Object.create ? (function(o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    var desc = Object.getOwnPropertyDescriptor(m, k);
    if (!desc || ("get" in desc ? !m.__esModule : desc.writable || desc.configurable)) {
      desc = { enumerable: true, get: function() { return m[k]; } };
    }
    Object.defineProperty(o, k2, desc);
}) : (function(o, m, k, k2) {
    if (k2 === undefined) k2 = k;
    o[k2] = m[k];
}));
var __setModuleDefault = (this && this.__setModuleDefault) || (Object.create ? (function(o, v) {
    Object.defineProperty(o, "default", { enumerable: true, value: v });
}) : function(o, v) {
    o["default"] = v;
});
var __importStar = (this && this.__importStar) || (function () {
    var ownKeys = function(o) {
        ownKeys = Object.getOwnPropertyNames || function (o) {
            var ar = [];
            for (var k in o) if (Object.prototype.hasOwnProperty.call(o, k)) ar[ar.length] = k;
            return ar;
        };
        return ownKeys(o);
    };
    return function (mod) {
        if (mod && mod.__esModule) return mod;
        var result = {};
        if (mod != null) for (var k = ownKeys(mod), i = 0; i < k.length; i++) if (k[i] !== "default") __createBinding(result, mod, k[i]);
        __setModuleDefault(result, mod);
        return result;
    };
})();
Object.defineProperty(exports, "__esModule", { value: true });
exports.activate = activate;
exports.deactivate = deactivate;
const vscode = __importStar(require("vscode"));
const fs = __importStar(require("node:fs"));
const path = __importStar(require("node:path"));
const os = __importStar(require("node:os"));
const node_crypto_1 = require("node:crypto");
const TARGETS = [
    { extensionId: "saoudrizwan.claude-dev", client: "cline", label: "Cline" },
    { extensionId: "rooveterinaryinc.roo-cline", client: "roo_code", label: "Roo Code" },
    { extensionId: "kilocode.kilo-code", client: "kilo", label: "Kilo Code" },
];
const POLL_MS = 2_000;
let pollTimer;
const activeCheckIns = [];
function addonsRoot() {
    const override = process.env.AGENT_HUD_DATA_DIR;
    if (override && override.trim().length > 0) {
        return path.join(override.trim(), "mcp", "addons");
    }
    const appData = process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
    return path.join(appData, "AgentHUD", "mcp", "addons");
}
function mailPath(client, kind, ...parts) {
    return path.join(addonsRoot(), client, kind, ...parts);
}
function writeAtomic(file, data) {
    const tmp = `${file}.${(0, node_crypto_1.randomUUID)()}.tmp`;
    fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
    fs.writeFileSync(tmp, JSON.stringify(data), { mode: 0o600 });
    fs.renameSync(tmp, file);
}
function readJson(file) {
    try {
        if (fs.statSync(file).size > 512 * 1024)
            return undefined;
        return JSON.parse(fs.readFileSync(file, "utf8"));
    }
    catch {
        return undefined;
    }
}
function removeQuiet(file) {
    try {
        fs.unlinkSync(file);
    }
    catch { }
}
function workspaceInfo() {
    const folder = vscode.workspace.workspaceFolders?.[0];
    const cwd = folder?.uri.fsPath || os.homedir();
    const digest = (0, node_crypto_1.createHash)("sha256").update(cwd.toLowerCase()).digest("hex").slice(0, 12);
    const title = folder?.name || vscode.workspace.name || path.basename(cwd) || "VS Code";
    return { cwd, title, sessionId: `vscode-${digest}` };
}
function checkIn(target, sessionId, cwd, title) {
    try {
        const file = mailPath(target.client, "sessions", `${sessionId}.json`);
        writeAtomic(file, {
            version: 1,
            at: Date.now(),
            pid: process.pid,
            cwd,
            title: `${target.label} · ${title}`,
            status: "idle",
            surface: "ide",
        });
        if (!activeCheckIns.some((row) => row.client === target.client && row.sessionId === sessionId)) {
            activeCheckIns.push({ client: target.client, sessionId });
        }
    }
    catch { }
}
function takePrompt(client, sessionId) {
    const folder = mailPath(client, "prompts", sessionId);
    let files = [];
    try {
        files = fs.readdirSync(folder).filter((name) => name.endsWith(".json"));
    }
    catch {
        return undefined;
    }
    const pending = [];
    for (const name of files) {
        const id = name.slice(0, -5);
        if (!/^m-[A-Za-z0-9_-]{1,178}$/.test(id))
            continue;
        const file = path.join(folder, name);
        const rec = readJson(file);
        if (!rec || typeof rec.text !== "string" || rec.id !== id || typeof rec.expiresAt !== "number")
            continue;
        pending.push({ file, at: rec.at || 0, id });
    }
    pending.sort((a, b) => a.at - b.at || a.id.localeCompare(b.id));
    for (const { file } of pending) {
        try {
            fs.closeSync(fs.openSync(`${file}.claim`, "wx", 0o600));
        }
        catch {
            continue;
        }
        const rec = readJson(file);
        if (!rec || typeof rec.text !== "string")
            continue;
        if (rec.expiresAt <= Date.now()) {
            try {
                writeAtomic(file, { expiredAt: Date.now() });
            }
            catch { }
            continue;
        }
        const takenAt = Date.now();
        const report = (fields) => {
            try {
                writeAtomic(file, { takenAt, ...fields });
            }
            catch { }
        };
        report({});
        return { record: rec, report };
    }
    return undefined;
}
async function dispatchToExtension(ext, text) {
    if (!ext.isActive) {
        await ext.activate();
    }
    const api = ext.exports;
    if (!api) {
        throw new Error("Extension does not expose an API object.");
    }
    if (typeof api.sendMessage === "function") {
        try {
            await Promise.resolve(api.sendMessage(text));
            return;
        }
        catch {
            await Promise.resolve(api.sendMessage({ text }));
            return;
        }
    }
    if (typeof api.startNewTask === "function") {
        try {
            await Promise.resolve(api.startNewTask({ task: text }));
            return;
        }
        catch {
            await Promise.resolve(api.startNewTask(text));
            return;
        }
    }
    throw new Error("Extension API exposes neither sendMessage nor startNewTask.");
}
async function pollOnce(output) {
    const { cwd, title, sessionId } = workspaceInfo();
    const readyLabels = [];
    for (const target of TARGETS) {
        const ext = vscode.extensions.getExtension(target.extensionId);
        if (!ext)
            continue;
        checkIn(target, sessionId, cwd, title);
        readyLabels.push(`${target.label} (${target.client}:${sessionId})`);
        const claimed = takePrompt(target.client, sessionId);
        if (!claimed)
            continue;
        try {
            await dispatchToExtension(ext, claimed.record.text);
            claimed.report({ startedAt: Date.now() });
            output?.appendLine(`Dispatched ${claimed.record.id} to ${target.label}`);
        }
        catch (err) {
            const msg = err instanceof Error ? err.message : String(err);
            claimed.report({ refused: msg });
            output?.appendLine(`Failed ${claimed.record.id} for ${target.label}: ${msg}`);
        }
    }
    return readyLabels;
}
function activate(context) {
    const output = vscode.window.createOutputChannel("Agent HUD Bridge");
    context.subscriptions.push(output);
    let running = false;
    const tick = async () => {
        if (running)
            return;
        running = true;
        try {
            await pollOnce(output);
        }
        finally {
            running = false;
        }
    };
    pollTimer = setInterval(() => {
        void tick();
    }, POLL_MS);
    void tick();
    context.subscriptions.push({
        dispose: () => {
            if (pollTimer) {
                clearInterval(pollTimer);
                pollTimer = undefined;
            }
        },
    });
    context.subscriptions.push(vscode.commands.registerCommand("agentHudBridge.status", async () => {
        const active = await pollOnce(output);
        const summary = active.length > 0 ? active.join(", ") : "No supported extensions detected";
        void vscode.window.showInformationMessage(`Agent HUD Bridge: ${summary}`);
    }));
    context.subscriptions.push(vscode.commands.registerCommand("agentHudBridge.checkInNow", async () => {
        const active = await pollOnce(output);
        void vscode.window.showInformationMessage(`Agent HUD Bridge checked in: ${active.length} target(s)`);
    }));
}
function deactivate() {
    if (pollTimer) {
        clearInterval(pollTimer);
        pollTimer = undefined;
    }
    for (const item of activeCheckIns) {
        const file = mailPath(item.client, "sessions", `${item.sessionId}.json`);
        const existing = readJson(file);
        if (existing?.pid === process.pid) {
            removeQuiet(file);
        }
    }
    activeCheckIns.length = 0;
}
