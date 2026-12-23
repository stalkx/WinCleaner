// Checks that every static i18n key used by the React frontend exists in both
// shared catalogs (crates/clearwin-i18n/translations/ru.txt and uk.txt), and
// that the catalogs keep matching keys and placeholder counts.
// Usage: node scripts/check-i18n.mjs [srcRoot] [translationsDir]
import fs from "node:fs";
import path from "node:path";

const srcRoot = process.argv[2] ?? "frontend/src";
const translationsDir =
  process.argv[3] ?? "crates/clearwin-i18n/translations";
const locales = ["ru", "uk"];

function normalize(value) {
  let out = "";
  let lastSpace = false;
  for (const ch of value) {
    if (ch === "\u2026") {
      out += "...";
      lastSpace = false;
      continue;
    }
    const mapped = ch
      .replace(/[\u2018\u2019\u2032]/g, "'")
      .replace(/[\u201C\u201D\u2033]/g, '"')
      .replace(/[\u2010-\u2014\u2212]/g, "-")
      .replace(/[\u00A0\u202F]/g, " ");
    if (mapped === " ") {
      if (lastSpace) continue;
      lastSpace = true;
    } else {
      lastSpace = false;
    }
    out += mapped;
  }
  return out.trim();
}

function placeholderCount(value) {
  return (value.match(/\{\}|\{[A-Za-z0-9_]+\}/g) ?? []).length;
}

function loadCatalog(file) {
  const catalog = new Map();
  const duplicates = [];
  for (const line of fs.readFileSync(file, "utf8").split(/\r?\n/)) {
    if (!line.includes("|||") || line.trim().startsWith("#")) continue;
    const index = line.indexOf("|||");
    const key = normalize(line.slice(0, index));
    if (!key) continue;
    if (catalog.has(key)) duplicates.push(key);
    catalog.set(key, line.slice(index + 3).trim());
  }
  return { catalog, duplicates };
}

const catalogs = {};
for (const locale of locales) {
  const file = path.join(translationsDir, `${locale}.txt`);
  catalogs[locale] = loadCatalog(file);
}

const found = new Set();
const walk = (dir) => {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walk(full);
    } else if (/\.(tsx?|jsx?)$/.test(entry.name)) {
      const text = fs.readFileSync(full, "utf8");
      const patterns = [
        /\bt\(\s*"((?:[^"\\]|\\.)*)"/g,
        /translator\(\s*"((?:[^"\\]|\\.)*)"/g,
        // Static labels translated through a variable (t(label), t(level.label)).
        /\blabel:\s*"((?:[^"\\]|\\.)*)"/g,
      ];
      for (const re of patterns) {
        let match;
        while ((match = re.exec(text))) {
          found.add(JSON.parse(`"${match[1]}"`));
        }
      }
      // PAGE_KEYS are passed to translator(key) and PAGE_HINTS values are
      // passed to translator(PAGE_HINTS[key]); neither is a literal call site.
      const keysMatch = text.match(/\bconst PAGE_KEYS\s*=\s*\[([\s\S]*?)\]\s*as const/);
      if (keysMatch) {
        for (const m of keysMatch[1].matchAll(/"((?:[^"\\]|\\.)*)"/g)) {
          found.add(JSON.parse(`"${m[1]}"`));
        }
      }
      const hintsMatch = text.match(/\bconst PAGE_HINTS[^=]*=\s*\{([\s\S]*?)\n\};/);
      if (hintsMatch) {
        for (const m of hintsMatch[1].matchAll(/"((?:[^"\\]|\\.)*)"/g)) {
          found.add(JSON.parse(`"${m[1]}"`));
        }
      }
    }
  }
};
walk(srcRoot);

let failed = false;

for (const locale of locales) {
  const { catalog, duplicates } = catalogs[locale];
  const missing = [...found]
    .filter((key) => !catalog.has(normalize(key)))
    .sort();
  console.log(
    `${locale}: entries: ${catalog.size} used keys: ${found.size} missing: ${missing.length} duplicates: ${duplicates.length}`,
  );
  for (const key of missing) console.log(` - ${locale} missing ${JSON.stringify(key)}`);
  for (const key of duplicates) console.log(` - ${locale} duplicate ${JSON.stringify(key)}`);
  if (missing.length > 0 || duplicates.length > 0) failed = true;
}

const ru = catalogs.ru.catalog;
const uk = catalogs.uk.catalog;
const onlyRu = [...ru.keys()].filter((key) => !uk.has(key)).sort();
const onlyUk = [...uk.keys()].filter((key) => !ru.has(key)).sort();
const placeholderMismatch = [...ru.keys()]
  .filter((key) => uk.has(key))
  .filter((key) => placeholderCount(ru.get(key)) !== placeholderCount(uk.get(key)))
  .sort();
console.log(
  `parity: only ru: ${onlyRu.length} only uk: ${onlyUk.length} placeholder mismatches: ${placeholderMismatch.length}`,
);
for (const key of onlyRu) console.log(` - only in ru: ${JSON.stringify(key)}`);
for (const key of onlyUk) console.log(` - only in uk: ${JSON.stringify(key)}`);
for (const key of placeholderMismatch) {
  console.log(` - placeholder mismatch: ${JSON.stringify(key)}`);
}
if (onlyRu.length > 0 || onlyUk.length > 0 || placeholderMismatch.length > 0) failed = true;

if (failed) process.exitCode = 1;
