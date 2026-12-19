// Checks that every static i18n key used by the React frontend exists in the
// shared Russian catalog (crates/clearwin-i18n/translations/ru.txt).
// Usage: node scripts/check-i18n.mjs [srcRoot] [catalogFile]
import fs from "node:fs";
import path from "node:path";

const srcRoot = process.argv[2] ?? "frontend/src";
const catalogFile = process.argv[3] ?? "crates/clearwin-i18n/translations/ru.txt";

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

const catalog = new Map();
for (const line of fs.readFileSync(catalogFile, "utf8").split(/\r?\n/)) {
  if (!line.includes("|||") || line.trim().startsWith("#")) continue;
  const index = line.indexOf("|||");
  const key = normalize(line.slice(0, index));
  if (key) catalog.set(key, line.slice(index + 3).trim());
}

const found = new Set();
const walk = (dir) => {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walk(full);
    } else if (/\.(tsx?|jsx?)$/.test(entry.name)) {
      const text = fs.readFileSync(full, "utf8");
      for (const re of [/\bt\(\s*"((?:[^"\\]|\\.)*)"/g, /translator\(\s*"((?:[^"\\]|\\.)*)"/g]) {
        let match;
        while ((match = re.exec(text))) {
          found.add(JSON.parse(`"${match[1]}"`));
        }
      }
    }
  }
};
walk(srcRoot);

const missing = [...found].filter((key) => !catalog.has(normalize(key))).sort();
console.log(`used keys: ${found.size} missing: ${missing.length}`);
for (const key of missing) console.log(` - ${JSON.stringify(key)}`);
if (missing.length > 0) process.exitCode = 1;
