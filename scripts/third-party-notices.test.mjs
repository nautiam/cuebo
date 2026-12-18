import assert from "node:assert/strict";
import { test } from "node:test";
import {
  incompatibility,
  missingTemplates,
  normalizeExpression,
  normalizeText,
  render,
  standardTexts,
} from "./third-party-notices.mjs";

const pkg = (name, version, licence, texts, kind = "crate") => ({
  name,
  version,
  kind,
  licence,
  url: `https://example.org/${name}`,
  texts,
});

test("the ways packages write one licence choice come to one expression", () => {
  assert.equal(normalizeExpression("MIT/Apache-2.0"), "Apache-2.0 OR MIT");
  assert.equal(normalizeExpression("Apache-2.0 / MIT"), "Apache-2.0 OR MIT");
  assert.equal(normalizeExpression("MIT OR Apache-2.0"), "Apache-2.0 OR MIT");
  assert.equal(
    normalizeExpression("(MIT OR Apache-2.0) AND Unicode-3.0"),
    "(MIT OR Apache-2.0) AND Unicode-3.0",
  );
  assert.equal(
    normalizeExpression("MIT/Apache-2.0 AND SSPL-1.0"),
    "(MIT OR Apache-2.0) AND SSPL-1.0",
  );
  assert.equal(normalizeExpression(null), null);
});

test("one compatible choice is enough, and every part of an AND must be", () => {
  assert.equal(incompatibility("Apache-2.0 OR MIT"), null);
  assert.equal(incompatibility("GPL-2.0-only OR MIT"), null);
  assert.equal(incompatibility("(MIT OR Apache-2.0) AND Unicode-3.0"), null);
  assert.equal(incompatibility("Apache-2.0 WITH LLVM-exception OR MIT"), null);
  assert.match(incompatibility("GPL-2.0-only"), /GPL-2\.0-only/);
  assert.match(incompatibility("MIT AND AGPL-3.0-only"), /AGPL-3\.0-only/);
  assert.match(incompatibility("SSPL-1.0 AND MIT"), /SSPL-1\.0/);
  assert.match(incompatibility("(GPL-2.0-only OR SSPL-1.0) AND MIT"), /SSPL-1\.0/);
  assert.match(incompatibility(normalizeExpression("MIT/Apache-2.0 AND SSPL-1.0")), /SSPL-1\.0/);
  assert.match(incompatibility("GPL-2.0-only WITH LLVM-exception"), /GPL-2\.0-only/);
  assert.match(incompatibility("MIT SSPL-1.0"), /not understood/);
  assert.match(incompatibility("Apache-2.0 WITH Commons-Clause"), /Commons-Clause/);
  assert.match(incompatibility("LicenseRef-Proprietary"), /LicenseRef-Proprietary/);
  assert.equal(incompatibility(null), "no licence");
});

test("copies of one text that differ only in line ends and trailing spaces are one text", () => {
  assert.equal(normalizeText("Line one  \r\nLine two\r\n\r\n"), "Line one\nLine two");
});

test("packages are grouped by licence and each text is written once per group", () => {
  const mit = "MIT License\n\nCopyright (c) Someone";
  const other = "MIT License\n\nCopyright (c) Someone else";
  const text = render([
    pkg("zeta", "1.0.0", "MIT", [mit]),
    pkg("alpha", "2.0.0", "MIT", [`${mit}\r\n`]),
    pkg("beta", "0.1.0", "MIT", [other], "npm"),
    pkg("gamma", "3.0.0", "MIT/Apache-2.0", ["Apache text", mit]),
    pkg("delta", "1.2.0", "Apache-2.0 OR MIT", []),
  ]);
  assert.match(text, /Licences:\n {2}Apache-2\.0 OR MIT: 2\n {2}MIT: 3\n/);
  const [, either, onlyMit] = text.split(/\n=+\nLicence: /);
  assert.match(either, /^Apache-2\.0 OR MIT\n/);
  assert.match(
    either,
    /Packages:\n {2}delta 1\.2\.0 \(Rust crate\)\n {2}gamma 3\.0\.0 \(Rust crate\)\n/,
  );
  assert.match(either, /Used by: gamma 3\.0\.0\n-+\n\nApache text\n/);
  assert.match(either, /Used by: gamma 3\.0\.0\n-+\n\nMIT License\n\nCopyright \(c\) Someone\n/);
  assert.match(
    either,
    /No licence file in the package[^\n]*\n-+\n {2}delta 1\.2\.0: https:\/\/example\.org\/delta\n/,
  );
  assert.match(
    onlyMit,
    /Packages:\n {2}alpha 2\.0\.0 \(Rust crate\)\n {2}beta 0\.1\.0 \(npm\)\n {2}zeta 1\.0\.0 \(Rust crate\)\n/,
  );
  assert.equal(onlyMit.split("Copyright (c) Someone\n").length - 1, 1, onlyMit);
  assert.match(onlyMit, /Used by: alpha 2\.0\.0, zeta 1\.0\.0\n/);
  assert.match(onlyMit, /Used by: beta 0\.1\.0\n-+\n\nMIT License\n\nCopyright \(c\) Someone else/);
});

test("the same input gives the same file whatever its order", () => {
  const packages = [
    pkg("a", "1.0.0", "MIT", ["A"]),
    pkg("b", "1.0.0", "ISC", ["B"]),
    pkg("a", "0.9.0", "MIT", ["A"]),
  ];
  assert.equal(render(packages), render([...packages].reverse()));
});

test("a package with no licence file gets the standard text of each licence it names", () => {
  const templates = new Map([
    ["MIT", "MIT License\n\n{copyright}\n\nPermission"],
    ["Zlib", "{copyright}\n\nZlib terms"],
  ]);
  const texts = standardTexts(
    {
      name: "x",
      licence: "Zlib OR Apache-2.0 OR MIT",
      authors: ["Ann Lee <ann@example.org>", "Bo"],
      url: "https://github.com/someone/x",
    },
    templates,
  );
  assert.deepEqual(texts, [
    "[Standard MIT text; the package ships no licence file.]\n\nMIT License\n\nCopyright (c) Ann Lee, Bo\n\nPermission",
    "[Standard Zlib text; the package ships no licence file.]\n\nCopyright (c) Ann Lee, Bo\n\nZlib terms",
  ]);
  const owner = standardTexts(
    { name: "y", licence: "MIT", authors: [], url: "https://github.com/someone/y.git" },
    templates,
  );
  assert.match(owner[0], /Copyright \(c\) someone\n/);
  const nobody = standardTexts({ name: "z", licence: "MIT", authors: [], url: null }, templates);
  assert.match(nobody[0], /Copyright \(c\) the z authors\n/);
  const registry = standardTexts(
    { name: "v", licence: "MIT", authors: [], url: "https://crates.io/crates/v" },
    templates,
  );
  assert.match(registry[0], /Copyright \(c\) the v authors\n/);
  const npm = standardTexts(
    { name: "u", licence: "MIT", authors: ["Cy Doe <cy@example.org> (https://cy.example.org)"] },
    templates,
  );
  assert.match(npm[0], /Copyright \(c\) Cy Doe\n/);
  assert.deepEqual(standardTexts({ name: "w", licence: "ISC", authors: [] }, templates), []);
});

test("each MPL-2.0 package says where the source of its covered files is", () => {
  const text = render([
    pkg("css", "0.3.1", "MPL-2.0", ["MPL text"]),
    pkg("m", "1.0.0", "MIT", ["M"]),
  ]);
  assert.match(
    text,
    /Packages:\n {2}css 0\.3\.1 \(Rust crate\)\n {4}Source code of the MPL-covered files: https:\/\/example\.org\/css \(version 0\.3\.1\)\n/,
  );
  assert.equal(text.split("Source code of the MPL-covered files").length - 1, 1);
  assert.match(text, /source code of Cuebo is at https:\/\/github\.com\/nautiam\/cuebo/);
});

test("a missing template matters for any part of an AND, and for an OR only when none is there", () => {
  const templates = new Map([["MIT", "{copyright}"]]);
  assert.deepEqual(missingTemplates("MIT OR Apache-2.0", templates), []);
  assert.deepEqual(missingTemplates("ISC OR 0BSD", templates), ["0BSD", "ISC"]);
  assert.deepEqual(missingTemplates("(MIT OR Apache-2.0) AND Unicode-3.0", templates), [
    "Unicode-3.0",
  ]);
  assert.deepEqual(missingTemplates("MIT OR (ISC AND 0BSD)", templates), []);
  assert.deepEqual(missingTemplates("(ISC OR Zlib) AND MIT", templates), ["ISC", "Zlib"]);
  assert.deepEqual(missingTemplates("Apache-2.0 WITH LLVM-exception OR MIT", templates), []);
});
