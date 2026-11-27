#!/usr/bin/env node
// Verifies that locales/{zh-CN,en,ja}.json share identical translation keys
// and identical {{placeholder}} variables for every key.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const languages = ["zh-CN", "en", "ja"];

const catalogs = Object.fromEntries(
  languages.map((lang) => {
    const path = join(root, "locales", `${lang}.json`);
    return [lang, JSON.parse(readFileSync(path, "utf8"))];
  }),
);

function placeholders(text) {
  const matches = [...String(text).matchAll(/\{\{([a-zA-Z0-9_]+)\}\}/g)].map(
    (m) => m[1],
  );
  return [...new Set(matches)].sort().join(",");
}

const base = languages[0];
const baseKeys = new Set(Object.keys(catalogs[base]));
const errors = [];

for (const lang of languages.slice(1)) {
  const keys = new Set(Object.keys(catalogs[lang]));
  for (const key of baseKeys) {
    if (!keys.has(key)) errors.push(`${lang}.json missing key: ${key}`);
  }
  for (const key of keys) {
    if (!baseKeys.has(key)) errors.push(`${lang}.json has extra key: ${key}`);
  }
}

for (const key of baseKeys) {
  const expected = placeholders(catalogs[base][key]);
  for (const lang of languages.slice(1)) {
    const val = catalogs[lang][key];
    if (val === undefined) continue;
    if (String(val).trim() === "") {
      errors.push(`${lang}.json has empty value for key: ${key}`);
    }
    const actual = placeholders(val);
    if (actual !== expected) {
      errors.push(
        `${lang}.json key "${key}" placeholder mismatch: expected [${expected}], got [${actual}]`,
      );
    }
  }
}

if (errors.length > 0) {
  for (const err of errors) console.error(err);
  process.exit(1);
}

console.log(
  `i18n check passed: ${baseKeys.size} keys verified across ${languages.join(", ")}.`,
);
