import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "vitest";

const SRC = resolve(process.cwd(), "src");

test("a focus that drops the outline draws a line at least 2 px thick instead", () => {
  const thin: string[] = [];
  const files = readdirSync(SRC, { recursive: true, encoding: "utf8" });
  for (const file of files.filter((name) => name.endsWith(".css"))) {
    const css = readFileSync(join(SRC, file), "utf8");
    for (const [, selector = "", body = ""] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
      if (!selector.includes(":focus-visible") || !/outline:\s*(none|0)/.test(body)) continue;
      const stops = [...body.matchAll(/var\(--accent\)\s+(\d+)px/g)].map(([, px]) => Number(px));
      const [from = 0, to = 0] = stops;
      if (stops.length !== 2 || to - from < 2) thin.push(`${file} ${selector.trim()}`);
    }
  }
  expect(thin).toEqual([]);
});
