#!/usr/bin/env node
// Usage: node scripts/third-party-notices.mjs [--check]
// Build, dev and proc-macro crates run on the build machine only, so they are left out.
// npm peer and optional packages are left out so the file is the same on every machine.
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
const TEMPLATES = join(ROOT, "scripts", "licenses");
const LICENCE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicen[cs]e)([-._].*)?$/i;
const RULE = "=".repeat(78);
const THIN = "-".repeat(78);
// The targets release.yml builds installers for.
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

export function normalizeExpression(expression) {
  if (!expression) return null;
  const spaced = expression.replace(/\s+/g, " ").trim();
  // "MIT/Apache-2.0 AND X" means (MIT OR Apache-2.0) AND X, not MIT OR (Apache-2.0 AND X).
  if (/[()]|\bAND\b|\bWITH\b/.test(spaced)) {
    return spaced.replace(
      /[^\s()/]+(?:\s*\/\s*[^\s()/]+)+/g,
      (run) => `(${run.split(/\s*\/\s*/).join(" OR ")})`,
    );
  }
  const text = spaced.replace(/\s*\/\s*/g, " OR ");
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

function licenceIds(expression) {
  const words = tokens(expression).filter((token) => !["(", ")", "AND", "OR"].includes(token));
  return words.filter((word, at) => word !== "WITH" && words[at - 1] !== "WITH");
}

function copyrightHolder({ name, authors, url }) {
  const names = (authors ?? []).map((author) =>
    author.replace(/\s*<[^>]*>|\s*\([^)]*\)/g, "").trim(),
  );
  if (names.some(Boolean)) return names.filter(Boolean).join(", ");
  // Only a code host's first path part is an owner; crates.io/crates/x is not "crates".
  const owner = url?.match(
    /^(?:git\+)?https?:\/\/(?:www\.)?(?:github\.com|gitlab\.com|codeberg\.org|bitbucket\.org)\/([^/]+)\//,
  )?.[1];
  return owner ?? `the ${name} authors`;
}

/** The licences of the expression a standard text is still needed for. */
export function missingTemplates(licence, templates) {
  const list = tokens(normalizeExpression(licence) ?? "");
  let at = 0;
  const either = () => {
    const choices = [both()];
    while (list[at] === "OR") {
      at += 1;
      choices.push(both());
    }
    return choices.some((missing) => missing.length === 0) ? [] : [...new Set(choices.flat())];
  };
  const both = () => {
    const parts = [one()];
    while (list[at] === "AND") {
      at += 1;
      parts.push(one());
    }
    return [...new Set(parts.flat())];
  };
  const one = () => {
    const token = list[at++];
    if (token === undefined || token === ")") return [];
    const missing = token === "(" ? either() : templates.has(token) ? [] : [token];
    if (token === "(") at += 1;
    if (list[at] === "WITH") at += 2;
    return missing;
  };
  return list.length === 0 ? [] : either().sort();
}

/** `templates`: SPDX id to text with a {copyright} line, as in scripts/licenses/. */
export function standardTexts(pkg, templates) {
  const holder = copyrightHolder(pkg);
  return [...new Set(licenceIds(normalizeExpression(pkg.licence) ?? ""))]
    .filter((id) => templates.has(id))
    .map(
      (id) =>
        `[Standard ${id} text; the package ships no licence file.]\n\n${templates
          .get(id)
          .replace("{copyright}", `Copyright (c) ${holder}`)}`,
    );
}

const byName = (a, b) =>
  a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en", { numeric: true });

const label = (pkg) => `${pkg.name} ${pkg.version}`;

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
    "The full source code of Cuebo is at https://github.com/nautiam/cuebo.",
    "",
    "The Linux packages use the distribution's own libraries (webkit2gtk, gtk, glib and",
    "others, mostly LGPL) under their own licences. WebView2 on Windows and the macOS",
    "frameworks are part of the operating system. Only Rust crates and npm packages are",
    "listed below.",
    "",
    "Made by scripts/third-party-notices.mjs. Do not edit it by hand.",
    "",
    "Licences:",
    ...keys.map((key) => `  ${key}: ${groups.get(key).length}`),
  ];
  for (const key of keys) {
    const members = [...groups.get(key)].sort(byName);
    out.push("", RULE, `Licence: ${key}`, RULE, "", "Packages:");
    // MPL-2.0 asks a binary to say where the source of the covered files is.
    const mpl = licenceIds(key).includes("MPL-2.0");
    for (const pkg of members) {
      out.push(`  ${label(pkg)} (${pkg.kind === "crate" ? "Rust crate" : "npm"})`);
      if (mpl) {
        out.push(
          `    Source code of the MPL-covered files: ${pkg.url ?? "no address given"} (version ${pkg.version})`,
        );
      }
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
  const cargo = (args) =>
    execFileSync("cargo", [...args, "--locked"], {
      cwd: ROOT,
      encoding: "utf8",
      maxBuffer: 256 * 1024 * 1024,
      // CI sets CARGO_TERM_COLOR=always, which wraps the "(*)" of cargo tree in colour codes.
      env: { ...process.env, CARGO_TERM_COLOR: "never" },
    });
  // cargo tree, unlike the metadata resolve, keeps build-time features (tauri-codegen's on
  // tauri-utils, say) apart, so crates only the build reaches stay out.
  const targets = TARGETS.flatMap((target) => ["--target", target]);
  const shipped = new Set(
    cargo(["tree", "-p", "cuebo", "-e", "normal,no-proc-macro", ...targets, "--prefix", "none"])
      .split("\n")
      .filter(Boolean)
      .map((line) => line.replace(/ \(.*\)$/, "")),
  );
  const platforms = TARGETS.flatMap((target) => ["--filter-platform", target]);
  const metadata = JSON.parse(cargo(["metadata", "--format-version", "1", ...platforms]));
  const key = (pkg) => `${pkg.name} v${pkg.version}`;
  const own = new Set(metadata.workspace_members);
  for (const pkg of metadata.packages) if (own.has(pkg.id)) shipped.delete(key(pkg));
  const found = metadata.packages.filter((pkg) => shipped.has(key(pkg)));
  if (found.length !== shipped.size) {
    const known = new Set(found.map(key));
    const odd = [...shipped].filter((name) => !known.has(name)).slice(0, 5);
    throw new Error(`cargo tree and cargo metadata disagree: ${odd.join(", ")}`);
  }
  return found.map((pkg) => ({
    name: pkg.name,
    version: pkg.version,
    kind: "crate",
    licence: pkg.license ?? null,
    url: pkg.repository ?? pkg.homepage ?? `https://crates.io/crates/${pkg.name}`,
    authors: pkg.authors,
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
      authors: [manifest.author, ...(manifest.contributors ?? [])]
        .map((one) => (typeof one === "string" ? one : one?.name))
        .filter(Boolean),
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
  const problems = [];
  for (const pkg of packages) {
    const why = incompatibility(normalizeExpression(pkg.licence));
    if (why) problems.push(`${label(pkg)} (${pkg.kind}): ${why}`);
  }
  const crateCount = packages.filter((pkg) => pkg.kind === "crate").length;
  console.error(`${crateCount} crates, ${packages.length - crateCount} npm packages`);
  const templates = new Map(
    readdirSync(TEMPLATES).map((name) => [
      name.replace(/\.txt$/, ""),
      readFileSync(join(TEMPLATES, name), "utf8"),
    ]),
  );
  for (const pkg of packages) {
    if (pkg.texts.some((one) => normalizeText(one))) continue;
    pkg.texts = standardTexts(pkg, templates);
    const missing = missingTemplates(pkg.licence, templates);
    const how =
      pkg.texts.length > 0 && missing.length === 0
        ? "standard text used"
        : "no standard text either";
    console.error(
      `no licence file, ${how}: ${label(pkg)} (${pkg.kind}), ${pkg.licence}, ${pkg.url}`,
    );
    if (missing.length > 0) {
      problems.push(
        `${label(pkg)} (${pkg.kind}): no licence file, no template for ${missing.join(", ")}`,
      );
    }
  }
  for (const problem of problems) console.error(`check the licence: ${problem}`);
  const text = render(packages);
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
