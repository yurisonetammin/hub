#!/usr/bin/env node
// Keeps source files small and readable (max 333 own lines, excluding Rust
// inline `#[cfg(test)] mod ...` blocks and standalone test files).
// Legacy large files tracked in scripts/file-size-allowances.json may shrink
// but must not grow; any new file exceeding 333 lines fails immediately.
//
//   node scripts/check-file-size.mjs           fail on violations
//   node scripts/check-file-size.mjs --update  record baseline allowances
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const limit = 333;
const root = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const allowancesPath = join(root, "scripts", "file-size-allowances.json");
const scanned = [
  join(root, "crates"),
  join(root, "apps", "desktop", "src"),
  join(root, "apps", "desktop", "src-tauri", "src"),
];
const skipped = new Set(["node_modules", "target", "dist", "gen", "vendor", "tests", "test"]);
const source = /\.(rs|ts|tsx|mjs)$/;
const testFile = /(^|_)tests?(_\w+)?\.rs$|\.test\.(ts|tsx|mjs)$|\.d\.ts$/;

function* sourceFiles(directory) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (skipped.has(entry.name)) continue;
    const path = join(directory, entry.name);
    if (entry.isDirectory()) yield* sourceFiles(path);
    else if (source.test(entry.name) && !testFile.test(entry.name)) yield path;
  }
}

function ownLines(path) {
  const lines = readFileSync(path, "utf8").split("\n");
  if (lines.at(-1) === "") lines.pop();
  if (!path.endsWith(".rs")) return lines.length;
  for (let index = 0; index < lines.length - 1; index++) {
    if (
      lines[index].trim() === "#[cfg(test)]" &&
      /^mod \w+ \{/.test(lines[index + 1].trim())
    ) {
      return index;
    }
  }
  return lines.length;
}

const sizes = {};
for (const directory of scanned) {
  if (!existsSync(directory)) continue;
  for (const path of sourceFiles(directory)) {
    const size = ownLines(path);
    if (size > limit) {
      sizes[relative(root, path).split(sep).join("/")] = size;
    }
  }
}

if (process.argv.includes("--update")) {
  const sorted = Object.fromEntries(
    Object.entries(sizes).sort(([a], [b]) => (a < b ? -1 : 1)),
  );
  writeFileSync(allowancesPath, `${JSON.stringify(sorted, null, 2)}\n`);
  console.log(`Updated ${relative(root, allowancesPath)}.`);
  process.exit(0);
}

const allowances = existsSync(allowancesPath)
  ? JSON.parse(readFileSync(allowancesPath, "utf8"))
  : {};

let failed = false;
for (const [file, size] of Object.entries(sizes)) {
  const allowed = allowances[file] ?? limit;
  if (size > allowed) {
    failed = true;
    console.error(
      allowances[file]
        ? `${file}: ${size} own lines exceeds baseline allowance ${allowed}. Split it rather than grow it.`
        : `${file}: ${size} own lines exceeds max ${limit}. Split along module seams.`,
    );
  }
}

if (failed) process.exit(1);

if (Object.entries(allowances).some(([file, size]) => (sizes[file] ?? 0) < size)) {
  console.log("Some listed files shrank; run `node scripts/check-file-size.mjs --update` to lock.");
}
console.log(`File size check passed: no file exceeded ${limit} lines (or baseline allowance).`);
