#!/usr/bin/env node
// Usage: node scripts/ci-shards.mjs a|b|c [cargo flags, e.g. --no-run] | check
// Splits `cargo test --workspace --release` over three CI machines: the engine's test binaries
// run one after another, and the slowest ones take minutes each.
import { execFileSync, spawnSync } from "node:child_process";
import { readdirSync } from "node:fs";

const ENGINE = "cuebo-engine";
const PINNED = { a: ["chase", "reconnect"], b: ["ltc_slots", "devices"] };

// New test files land in c without a change here.
const engineTests = () =>
  readdirSync("crates/engine/tests")
    .filter((name) => name.endsWith(".rs"))
    .map((name) => name.slice(0, -".rs".length));
const rest = () => engineTests().filter((name) => !Object.values(PINNED).flat().includes(name));
const only = (names) => names.flatMap((name) => ["--test", name]);
const test = ["test", "--release", "--no-fail-fast"];

const SHARDS = {
  a: () => [[...test, "-p", ENGINE, ...only(PINNED.a)]],
  b: () => [[...test, "-p", ENGINE, ...only(PINNED.b)]],
  c: () => [
    [...test, "--workspace", "--exclude", ENGINE],
    [...test, "-p", ENGINE, "--lib", "--bins", "--examples", ...only(rest())],
    // --doc cannot be mixed with the other target flags.
    [...test, "-p", ENGINE, "--doc"],
  ],
};

// The other packages run whole in c, so only the engine's test targets can be missed or doubled.
function check() {
  const metadata = JSON.parse(
    execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], {
      encoding: "utf8",
      maxBuffer: 1 << 28,
    }),
  );
  const engine = metadata.packages.find((one) => one.name === ENGINE);
  if (!engine) return [`no package ${ENGINE}`];
  const problems = [];
  const known = ["lib", "bin", "test", "example", "custom-build"];
  for (const target of engine.targets) {
    const odd = target.kind.filter((kind) => !known.includes(kind));
    if (odd.length) problems.push(`${target.name}: kind ${odd} is in no shard`);
  }
  const want = engine.targets.filter((target) => target.kind.includes("test")).map((t) => t.name);
  const got = [...PINNED.a, ...PINNED.b, ...rest()];
  for (const name of new Set([...want, ...got])) {
    const times = got.filter((one) => one === name).length;
    if (!want.includes(name)) problems.push(`${name}: in a shard but not a test target`);
    else if (times !== 1) problems.push(`${name}: runs ${times} times`);
  }
  return problems;
}

const shard = process.argv[2];
if (shard === "check") {
  const problems = check();
  for (const problem of problems) console.error(`error: ${problem}`);
  if (problems.length) process.exit(1);
  console.log(`a: ${PINNED.a.join(" ")}\nb: ${PINNED.b.join(" ")}\nc: ${rest().join(" ")}`);
} else if (SHARDS[shard]) {
  let failed = 0;
  for (const args of SHARDS[shard]().map((one) => [...one, ...process.argv.slice(3)])) {
    console.log(`cargo ${args.join(" ")}`);
    if (spawnSync("cargo", args, { stdio: "inherit" }).status !== 0) failed += 1;
  }
  process.exit(failed ? 1 : 0);
} else {
  console.error("usage: node scripts/ci-shards.mjs a|b|c|check");
  process.exit(2);
}
