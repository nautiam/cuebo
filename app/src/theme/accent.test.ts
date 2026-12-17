import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "vitest";

const SRC = resolve(process.cwd(), "src");

test("text on the accent is in --on-accent", () => {
  const wrong: string[] = [];
  const files = readdirSync(SRC, { recursive: true, encoding: "utf8" });
  for (const file of files.filter((name) => name.endsWith(".css"))) {
    const css = readFileSync(join(SRC, file), "utf8");
    for (const [, selector = "", body = ""] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
      if (!/background: var\(--accent\);/.test(body)) continue;
      const color = body.match(/(?:^|[;\s])color: ([^;]+);/)?.[1];
      if (color && color !== "var(--on-accent)") wrong.push(`${file} ${selector.trim()}: ${color}`);
    }
  }
  expect(wrong).toEqual([]);
});
