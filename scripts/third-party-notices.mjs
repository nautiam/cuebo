#!/usr/bin/env node
// Usage: node scripts/third-party-notices.mjs [--check]
//
// Writes THIRD-PARTY-NOTICES.txt at the repository root: every Rust crate and npm package
// the app ships, grouped by licence, with the licence texts the packages carry. With
// --check, writes nothing and fails when the file is out of date or a licence needs a look.
//
// Crates: the normal dependencies of the cuebo crate, followed through normal dependencies
// only, on the targets the installers are built for (TARGETS, as in release.yml). Build and
// dev dependencies run on the build machine and are not shipped. Workspace crates are Cuebo's own. npm: the "dependencies" of app/package.json,
// followed through "dependencies" only. Peer and optional packages are left out, so a
// platform-specific package never makes the file differ from one machine to another.
import { execFileSync } from "node:child_process";
import {
  existsSync,
  readdirSync,
  readFileSync,
  realpathSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const OUTPUT = join(ROOT, "THIRD-PARTY-NOTICES.txt");
const LICENCE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicen[cs]e)([-._].*)?$/i;
const RULE = "=".repeat(78);
const THIN = "-".repeat(78);
const TARGETS = [
  "x86_64-unknown-linux-gnu",
  "x86_64-pc-windows-msvc",
  "aarch64-apple-darwin",
  "x86_64-apple-darwin",
];

// Each can be combined with GPL-3.0-or-later.
const COMPATIBLE = new Set([
  "0BSD",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BSL-1.0",
  "CC0-1.0",
  "GPL-2.0-or-later",
  "GPL-3.0-only",
  "GPL-3.0-or-later",
  "ISC",
  "LGPL-2.1-or-later",
  "LGPL-3.0-or-later",
  "MIT",
  "MIT-0",
  "MPL-2.0",
  "Unicode-3.0",
  "Unicode-DFS-2016",
  "Unlicense",
  "Zlib",
]);
const EXCEPTIONS = new Set(["LLVM-exception"]);

/** One SPDX expression for the many ways packages write one: "MIT/Apache-2.0", any order. */
export function normalizeExpression(expression) {
  if (!expression) return null;
  const text = expression
    .replace(/\s*\/\s*/g, " OR ")
    .replace(/\s+/g, " ")
    .trim();
  if (/[()]|\bAND\b|\bWITH\b/.test(text)) return text;
  return [...new Set(text.split(" OR "))].sort((a, b) => a.localeCompare(b, "en")).join(" OR ");
}

function tokens(expression) {
  return expression.match(/\(|\)|[^\s()]+/g) ?? [];
}

/** Why the expression cannot go with GPL-3.0-or-later, or null when it can. */
export function incompatibility(expression) {
  if (!expression) return "no licence";
  const list = tokens(expression);
  let at = 0;
  const unknown = new Set();
  const either = () => {
    let ok = both();
    while (list[at] === "OR") {
      at += 1;
      ok = both() || ok;
    }
    return ok;
  };
  const both = () => {
    let ok = one();
    while (list[at] === "AND") {
      at += 1;
      ok = one() && ok;
    }
    return ok;
  };
  const one = () => {
    const token = list[at++];
    if (token === "(") {
      const ok = either();
      if (list[at++] !== ")") throw new Error(`unbalanced: ${expression}`);
      return ok;
    }
    let ok = COMPATIBLE.has(token);
    if (!ok) unknown.add(token);
    if (list[at] === "WITH") {
      const exception = list[at + 1];
      at += 2;
      if (!EXCEPTIONS.has(exception)) {
        unknown.add(`WITH ${exception}`);
        ok = false;
      }
    }
    return ok;
  };
  const ok = either();
  if (at !== list.length) return `not understood: ${expression}`;
  return ok ? null : `not known to go with GPL-3.0-or-later: ${[...unknown].join(", ")}`;
}

/** Line ends and trailing spaces differ between copies of the same text. */
export function normalizeText(text) {
  return text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.trimEnd())
    .join("\n")
    .trim();
}

const byName = (a, b) =>
  a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en", { numeric: true });

const label = (pkg) => `${pkg.name} ${pkg.version}`;

/**
 * `packages`: { name, version, kind: "crate" | "npm", licence, url, texts: string[] }.
 * Returns the file's text.
 */
export function render(packages) {
  const groups = new Map();
  for (const pkg of packages) {
    const key = normalizeExpression(pkg.licence) ?? "No licence given";
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(pkg);
  }
  const keys = [...groups.keys()].sort((a, b) => a.localeCompare(b, "en"));
  const out = [
    "THIRD-PARTY NOTICES",
    "",
    "Cuebo ships the software below, written by others. Each package is under its own",
    "licence, given here with the licence texts the package carries.",
    "",
    "Made by scripts/third-party-notices.mjs. Do not edit it by hand.",
    "",
    "Licences:",
    ...keys.map((key) => `  ${key}: ${groups.get(key).length}`),
  ];
  for (const key of keys) {
    const members = [...groups.get(key)].sort(byName);
    out.push("", RULE, `Licence: ${key}`, RULE, "", "Packages:");
    for (const pkg of members) {
      out.push(`  ${label(pkg)} (${pkg.kind === "crate" ? "Rust crate" : "npm"})`);
    }
    const texts = new Map();
    const bare = [];
    for (const pkg of members) {
      const own = [...new Set(pkg.texts.map(normalizeText).filter(Boolean))];
      if (own.length === 0) bare.push(pkg);
      for (const text of own) {
        if (!texts.has(text)) texts.set(text, []);
        texts.get(text).push(pkg);
      }
    }
    for (const [text, users] of texts) {
      out.push("", THIN, `Used by: ${users.map(label).join(", ")}`, THIN, "", text);
    }
    if (bare.length > 0) {
      out.push(
        "",
        THIN,
        "No licence file in the package; the licence is the one named above.",
        THIN,
      );
      for (const pkg of bare) out.push(`  ${label(pkg)}: ${pkg.url ?? "no address given"}`);
    }
  }
  return `${out.join("\n")}\n`;
}

function licenceTexts(dir, extra) {
  const names = new Set(extra ? [extra] : []);
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (LICENCE_FILE.test(name) && statSync(path).isFile()) names.add(name);
    // REUSE keeps one file per licence in LICENSES/.
    if (/^licen[cs]es$/i.test(name) && statSync(path).isDirectory()) {
      for (const inner of readdirSync(path)) names.add(join(name, inner));
    }
  }
  return [...names]
    .sort((a, b) => a.localeCompare(b, "en"))
    .map((name) => join(dir, name))
    .filter((path) => existsSync(path) && statSync(path).isFile())
    .map((path) => readFileSync(path, "utf8"));
}

function crates() {
  const platforms = TARGETS.flatMap((target) => ["--filter-platform", target]);
  const json = execFileSync(
    "cargo",
    ["metadata", "--format-version", "1", "--locked", ...platforms],
    {
      cwd: ROOT,
      encoding: "utf8",
      maxBuffer: 256 * 1024 * 1024,
    },
  );
  const metadata = JSON.parse(json);
  const packages = new Map(metadata.packages.map((pkg) => [pkg.id, pkg]));
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const own = new Set(metadata.workspace_members);
  const root = metadata.packages.find((pkg) => pkg.name === "cuebo" && own.has(pkg.id));
  if (!root) throw new Error("no cuebo crate in the workspace");
  const seen = new Set();
  const stack = [root.id];
  while (stack.length > 0) {
    const id = stack.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some((kind) => kind.kind === null)) stack.push(dep.pkg);
    }
  }
  return [...seen]
    .filter((id) => !own.has(id))
    .map((id) => packages.get(id))
    .map((pkg) => ({
      name: pkg.name,
      version: pkg.version,
      kind: "crate",
      licence: pkg.license ?? null,
      url: pkg.repository ?? pkg.homepage ?? `https://crates.io/crates/${pkg.name}`,
      texts: licenceTexts(dirname(pkg.manifest_path), pkg.license_file),
    }));
}

function packageDir(from, name) {
  for (let dir = from; ; dir = dirname(dir)) {
    const candidate = join(dir, "node_modules", name);
    if (existsSync(join(candidate, "package.json"))) return realpathSync(candidate);
    if (dirname(dir) === dir) throw new Error(`${name} is not installed: run pnpm install`);
  }
}

function npmLicence(manifest) {
  if (typeof manifest.license === "string") return manifest.license;
  if (manifest.license?.type) return manifest.license.type;
  if (Array.isArray(manifest.licenses)) {
    return manifest.licenses.map((one) => one.type ?? one).join(" OR ");
  }
  return null;
}

function npmPackages() {
  const app = join(ROOT, "app");
  const found = new Map();
  const visit = (from, name) => {
    const dir = packageDir(from, name);
    if (found.has(dir)) return;
    const manifest = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    const repository = manifest.repository?.url ?? manifest.repository;
    found.set(dir, {
      name: manifest.name,
      version: manifest.version,
      kind: "npm",
      licence: npmLicence(manifest),
      url: (typeof repository === "string" ? repository : null) ?? manifest.homepage ?? null,
      texts: licenceTexts(dir),
    });
    for (const dep of Object.keys(manifest.dependencies ?? {})) visit(dir, dep);
  };
  const manifest = JSON.parse(readFileSync(join(app, "package.json"), "utf8"));
  for (const dep of Object.keys(manifest.dependencies ?? {})) visit(app, dep);
  return [...found.values()];
}

function main() {
  const check = process.argv.includes("--check");
  const packages = [...crates(), ...npmPackages()];
  const text = render(packages);
  const problems = [];
  for (const pkg of packages) {
    const why = incompatibility(normalizeExpression(pkg.licence));
    if (why) problems.push(`${label(pkg)} (${pkg.kind}): ${why}`);
  }
  const bare = packages.filter((pkg) => pkg.texts.every((one) => !normalizeText(one)));
  const crateCount = packages.filter((pkg) => pkg.kind === "crate").length;
  console.error(`${crateCount} crates, ${packages.length - crateCount} npm packages`);
  for (const pkg of bare) {
    console.error(`no licence file: ${label(pkg)} (${pkg.kind}), ${pkg.licence}, ${pkg.url}`);
  }
  for (const problem of problems) console.error(`check the licence: ${problem}`);
  if (check) {
    const now = existsSync(OUTPUT) ? readFileSync(OUTPUT, "utf8").replace(/\r\n/g, "\n") : "";
    if (now !== text) {
      console.error(
        "THIRD-PARTY-NOTICES.txt is out of date: run node scripts/third-party-notices.mjs",
      );
      process.exitCode = 1;
    }
  } else {
    writeFileSync(OUTPUT, text);
  }
  if (problems.length > 0) process.exitCode = 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) main();
