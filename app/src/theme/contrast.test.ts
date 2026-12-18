import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";

const SRC = resolve(process.cwd(), "src");
const css = (file: string) => readFileSync(resolve(SRC, file), "utf8");

const tokens = new Map(
  [...css("theme/tokens.css").matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6});/gi)].map(
    ([, name = "", value = ""]) => [name, value],
  ),
);
const token = (name: string) => {
  const value = tokens.get(name);
  if (!value) throw new Error(`no ${name} in tokens.css`);
  return value;
};

const rgb = (hex: string) => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
// `top` drawn at `opacity` over `under`, as the browser composes it.
const over = (top: string, under: string, opacity: number) => {
  const [a, b] = [rgb(top), rgb(under)];
  return `#${a
    .map((v, i) =>
      Math.round(v * opacity + (b[i] ?? 0) * (1 - opacity))
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
};
const luminance = (hex: string) => {
  const [r = 0, g = 0, b = 0] = rgb(hex).map((v) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
/** WCAG 2 contrast ratio. */
const ratio = (a: string, b: string) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
};

test("the ratios are WCAG's", () => {
  expect(ratio("#ffffff", "#000000")).toBeCloseTo(21, 5);
  expect(ratio("#a8a49e", "#1c1c1b")).toBeCloseTo(6.88, 2);
});

test("body text and dim text are AA on the panel and on raised", () => {
  for (const text of ["--text", "--text-body", "--text-dim"]) {
    for (const under of ["--bg", "--panel", "--raised"]) {
      expect(ratio(token(text), token(under)), `${text} on ${under}`).toBeGreaterThanOrEqual(4.5);
    }
  }
});

// Opacity a rule in cues.css gives `selector`, 1 if none does.
const opacityIn = (selector: string) => {
  for (const [, list = "", body = ""] of css("panels/cues.css")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (!list.split(",").some((one) => one.trim() === selector)) continue;
    const value = /opacity:\s*([\d.]+)/.exec(body)?.[1];
    if (value) return Number(value);
  }
  return 1;
};
// Solo-dimmed and Show Mode chips still take an Alt-click, so both must stay AA.
const FADED = [".cue-chip[data-dimmed]", ".cue-chip[data-show-locked]"];
const faded = (chip: string, part: string) => opacityIn(chip) * opacityIn(`${chip} ${part}`);

test("a solo-dimmed cue type keeps its name at 0.6", () => {
  expect(faded(".cue-chip[data-dimmed]", ".cue-chip-name")).toBeCloseTo(0.6, 5);
});

test.each(FADED)("%s: the name stays AA", (chip) => {
  const raised = token("--raised");
  const name = over(token("--text"), raised, faded(chip, ".cue-chip-name"));
  expect(ratio(name, raised)).toBeGreaterThanOrEqual(4.5);
});

test.each(FADED)("%s: the key badge stays AA", (chip) => {
  const raised = token("--raised");
  const opacity = faded(chip, ".cue-chip-key");
  const text = over(token("--text-dim"), raised, opacity);
  const badge = over(token("--bg"), raised, opacity);
  expect(ratio(text, badge)).toBeGreaterThanOrEqual(4.5);
});

test("a form control's border stands out 3:1 from the panel and the page it sits on", () => {
  for (const under of ["--panel", "--bg"]) {
    expect(ratio(token("--border-control"), token(under)), under).toBeGreaterThanOrEqual(3);
  }
});

test("inputs, selects and text areas draw their border in --border-control", () => {
  const wrong: string[] = [];
  const files = readdirSync(SRC, { recursive: true, encoding: "utf8" });
  for (const file of files.filter((name) => name.endsWith(".css"))) {
    for (const [, selector = "", body = ""] of css(file).matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
      const control =
        /\b(input|select|textarea)\b/.test(selector) ||
        /\.(cue-type-name|cue-type-colour|start-template)\b/.test(selector);
      if (control && /border(-color)?:[^;]*var\(--border\)/.test(body)) {
        wrong.push(`${file} ${selector.trim()}`);
      }
    }
  }
  expect(wrong).toEqual([]);
});
