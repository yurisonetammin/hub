#!/usr/bin/env node
// Enforces platform-boundary hygiene modeled on agent-hud-open:
// Shared Rust code (hud-core, hud-l10n, hud-hook, and desktop host root files)
// may only use #[cfg(...)] naming `windows` or `target_os` directly above a
// `mod` or `use` selector. All OS-specific implementations live in
// `crates/hud-platform-win` or files/folders named `windows` / `*_windows.rs`.
import { readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const scanned = [
  join(root, "crates", "hud-core"),
  join(root, "crates", "hud-l10n"),
  join(root, "crates", "hud-hook"),
  join(root, "apps", "desktop", "src-tauri", "src"),
];
const skipped = new Set(["node_modules", "target", "dist", "gen", "vendor"]);
const platform = /\b(target_os|target_env|unix|windows|target_family)\b/;
const selector = /^((pub(\([^)]*\))?\s+)?(mod|use)\s|compile_error!)/;

function* rustFiles(directory) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (skipped.has(entry.name)) continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) yield* rustFiles(path);
    else if (entry.name.endsWith(".rs")) yield path;
  }
}

function isHostSpecific(path) {
  const parts = relative(root, path).split(sep);
  if (parts.includes("hud-platform-win")) return true;
  return parts.some((part) => {
    const stem = part.replace(/\.rs$/, "");
    return stem === "windows" || stem.endsWith("_windows");
  });
}

const violations = [];
for (const directory of scanned) {
  for (const path of rustFiles(directory)) {
    if (isHostSpecific(path)) continue;
    const lines = readFileSync(path, "utf8").split("\n");
    lines.forEach((line, index) => {
      const code = line.replace(/\/\/.*$/, "");
      if (/cfg!\s*\(/.test(code) && platform.test(code)) {
        violations.push([path, index, "cfg!() checking OS/platform in shared code"]);
        return;
      }
      if (!/#\[cfg(_attr)?\s*\(/.test(code) || !platform.test(code)) return;
      let next = index + 1;
      while (next < lines.length && /^\s*(#\[|\/\/|$)/.test(lines[next])) {
        next += 1;
      }
      if (!selector.test((lines[next] ?? "").trim())) {
        violations.push([
          path,
          index,
          "platform #[cfg] not selecting a mod or use item",
        ]);
      }
    });
  }
}

if (violations.length > 0) {
  for (const [path, index, reason] of violations) {
    console.error(`${relative(root, path)}:${index + 1}: ${reason}`);
  }
  console.error(
    `\nFound ${violations.length} platform-boundary violation(s) in shared code.`,
  );
  process.exit(1);
}

console.log("Platform boundary check passed: shared code only uses mod/use selectors.");
