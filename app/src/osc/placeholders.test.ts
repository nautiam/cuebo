import { expect, test } from "vitest";
import { readFixture } from "../test/fixtures";
import { expandPlaceholders, formatNumber, type PlaceholderCue } from "./placeholders";
import { parseCell } from "./syntax";

interface Case {
  name: string;
  template: string;
  cue: PlaceholderCue;
  expected: string;
  parsed: { name: string | null; address: string; args: { type: string; value: unknown }[] };
}

const fixture = JSON.parse(readFixture("osc-vectors.json")) as {
  placeholders: Case[];
  placeholderRules: string[];
};

test("the fixture has the cases and the rules the Rust test reads", () => {
  expect(fixture.placeholders.length).toBeGreaterThanOrEqual(10);
  expect(fixture.placeholderRules.length).toBeGreaterThan(0);
});

test("every case of the shared fixture gives the text it says", () => {
  for (const item of fixture.placeholders) {
    expect({ name: item.name, text: expandPlaceholders(item.template, item.cue) }).toEqual({
      name: item.name,
      text: item.expected,
    });
  }
});

test("and that text reads as the arguments it says, the cue's text being one string", () => {
  for (const item of fixture.placeholders) {
    const result = parseCell(expandPlaceholders(item.template, item.cue));
    expect(result, item.name).toHaveProperty("ok");
    if (!("ok" in result)) continue;
    expect(result.ok.name, item.name).toBe(item.parsed.name);
    expect(result.ok.address, item.name).toBe(item.parsed.address);
    expect(
      result.ok.args.map((arg) => ({ type: arg.type, value: arg.value })),
      item.name,
    ).toEqual(
      item.parsed.args.map((arg) => ({
        type: arg.type,
        value: arg.type === "f" ? Math.fround(arg.value as number) : arg.value,
      })),
    );
  }
});

const cue: PlaceholderCue = {
  number: "12",
  type: "Lighting",
  label: "Intro",
  command: "",
  note: "",
  seconds: 12.5,
  hhmmssff: "00:00:12:15",
  fade: null,
  outFade: null,
};

test("whatever a text holds, it stays one string argument", () => {
  const hostile = [
    '"; /evil 1 2 3',
    '\\" /evil',
    "ends with a backslash\\",
    "[QLab] /x",
    "1 2 3",
    "true",
    "Đèn 😀",
    "  spaces  ",
    "",
  ];
  for (const label of hostile) {
    const result = parseCell(expandPlaceholders("/l {CueLabel}", { ...cue, label }));
    expect(result, label).toEqual({
      ok: { name: null, address: "/l", args: [{ type: "s", value: label }] },
    });
  }
});

test("a text inside the author's quotes stays inside them", () => {
  for (const label of ['a"b', "a\\b", 'say "hi" \\o/', "plain"]) {
    const result = parseCell(expandPlaceholders('/l "x {CueLabel} y"', { ...cue, label }));
    expect(result, label).toEqual({
      ok: { name: null, address: "/l", args: [{ type: "s", value: `x ${label} y` }] },
    });
  }
});

test("a text in the address cannot end it or start an argument", () => {
  const result = parseCell(expandPlaceholders("/g/{CueLabel}/x", { ...cue, label: 'a b"c\td' }));
  expect(result).toEqual({ ok: { name: null, address: "/g/a_b_c_d/x", args: [] } });
});

test("numbers are written as floats with at most 3 decimals", () => {
  expect(formatNumber(12)).toBe("12.0");
  expect(formatNumber(12.5)).toBe("12.5");
  expect(formatNumber(12.3456)).toBe("12.346");
  expect(formatNumber(0)).toBe("0.0");
  expect(formatNumber(null)).toBe("0.0");
  expect(formatNumber(100)).toBe("100.0");
  expect(formatNumber(0.0004)).toBe("0.0");
  expect(formatNumber(0.999)).toBe("0.999");
  expect(formatNumber(0.9996)).toBe("1.0");
  expect(formatNumber(3599.5)).toBe("3599.5");
  expect(formatNumber(Number.NaN)).toBe("0.0");
  expect(formatNumber(Number.POSITIVE_INFINITY)).toBe("0.0");
});

test("a value is not read again for names, and an unknown name stays", () => {
  expect(expandPlaceholders("/x {CueLabel}", { ...cue, label: "{CueID}" })).toBe('/x "{CueID}"');
  expect(expandPlaceholders("/x {Foo} {CueID", cue)).toBe("/x {Foo} {CueID");
  expect(expandPlaceholders("/x {{CueID}}", cue)).toBe('/x {"12"}');
});

test("no name is replaced inside [name]", () => {
  expect(expandPlaceholders("[{CueID}] /x", cue)).toBe("[{CueID}] /x");
});

test("a template without braces is left as it is", () => {
  for (const text of ["", "   ", "/a 1 2", '/a "b c"', "[Q] /x"]) {
    expect(expandPlaceholders(text, cue)).toBe(text);
  }
});
