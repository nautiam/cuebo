import { expect, test } from "vitest";
import { readFixture } from "../test/fixtures";
import {
  type CellErrorKind,
  type CellResult,
  fitsCell,
  MAX_CELL_CHARS,
  type OscArg,
  parseCell,
} from "./syntax";

interface FixtureArg {
  type: OscArg["type"];
  value: number | string | boolean;
}
interface FixtureCell {
  text: string;
  ok?: { name: string | null; address: string; args: FixtureArg[] };
  err?: { at: number; kind: string };
}

const fixture = JSON.parse(readFixture("osc-vectors.json")) as { cells: FixtureCell[] };

// A float travels as 32 bits, so the number in the file is compared as one.
const comparable = (arg: FixtureArg): OscArg =>
  ({
    type: arg.type,
    value: arg.type === "f" ? Math.fround(arg.value as number) : arg.value,
  }) as OscArg;

function expected(cell: FixtureCell): CellResult {
  if (cell.ok) {
    return { ok: { ...cell.ok, args: cell.ok.args.map(comparable) } };
  }
  return { err: cell.err as { at: number; kind: CellErrorKind } };
}

test("the fixture has the cells the Rust reader is tested on", () => {
  expect(fixture.cells.length).toBeGreaterThanOrEqual(70);
  expect(fixture.cells.filter((cell) => cell.ok).length).toBeGreaterThanOrEqual(30);
});

test("every cell of the shared fixture reads as it does in Rust", () => {
  for (const cell of fixture.cells) {
    expect({ text: cell.text, result: parseCell(cell.text) }).toEqual({
      text: cell.text,
      result: expected(cell),
    });
  }
});

test("a position is counted in code points, as Rust counts characters", () => {
  // "😀" is two UTF-16 units; counting those would put the error one place further on.
  expect(parseCell('/a "😀" 1,5')).toEqual({ err: { at: 7, kind: "BadNumber" } });
  expect(parseCell('/a "Đ" 1,5')).toEqual({ err: { at: 7, kind: "BadNumber" } });
});

test("a packet is measured in UTF-8 bytes with the padding, as Rust writes it", () => {
  // Four strings of 256 bytes: each fits, the whole packet does not.
  const emoji = `"${"😀".repeat(64)}"`;
  expect(parseCell(`/s ${emoji} ${emoji} ${emoji} ${emoji}`)).toEqual({
    err: { at: 0, kind: "PacketTooLong" },
  });
  // Three of them are 4 + 8 + 3 * 260 = 792 bytes.
  expect(parseCell(`/s ${emoji} ${emoji} ${emoji}`)).toHaveProperty("ok");
  // A string of 256 bytes made of 2-byte letters, then one of 257 bytes.
  expect(parseCell(`/s "${"é".repeat(128)}"`)).toHaveProperty("ok");
  expect(parseCell(`/s "${"é".repeat(128)}a"`)).toEqual({
    err: { at: 3, kind: "StringTooLong" },
  });
});

test("the limit of a cell is 512 characters, and a longer text is refused unread", () => {
  expect(parseCell(`/a ${"x".repeat(MAX_CELL_CHARS - 3)}`)).toHaveProperty(
    "err.kind",
    "StringTooLong",
  );
  expect(parseCell(`/a ${"x".repeat(MAX_CELL_CHARS)}`)).toEqual({
    err: { at: MAX_CELL_CHARS, kind: "TooLong" },
  });
  expect(parseCell("😀".repeat(MAX_CELL_CHARS + 1))).toEqual({
    err: { at: MAX_CELL_CHARS, kind: "TooLong" },
  });
  const started = Date.now();
  expect(parseCell("1 ".repeat(5_000_000))).toEqual({
    err: { at: MAX_CELL_CHARS, kind: "TooLong" },
  });
  expect(Date.now() - started).toBeLessThan(500);
});

test("fitsCell counts characters", () => {
  expect(fitsCell("x".repeat(512))).toBe(true);
  expect(fitsCell("x".repeat(513))).toBe(false);
  expect(fitsCell("😀".repeat(512))).toBe(true);
  expect(fitsCell("😀".repeat(513))).toBe(false);
  expect(fitsCell("")).toBe(true);
});

test("white space is what Rust calls white space", () => {
  // U+0085 and U+FEFF are the two on which `\s` of JavaScript and `char::is_whitespace` differ.
  expect(parseCell("/a\u0085b")).toEqual({
    ok: { name: null, address: "/a", args: [{ type: "s", value: "b" }] },
  });
  expect(parseCell("/a\ufeffb")).toEqual({
    ok: { name: null, address: "/a\ufeffb", args: [] },
  });
});

test("no text makes it throw", () => {
  let state = 0x5eed;
  const next = () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state;
  };
  const alphabet = [...'/ []"\\\t.,-+eE0123456789abcxyz{}Đé😀\u00a0\u0000\u2028\ud800'];
  for (let round = 0; round < 20000; round++) {
    let text = "";
    const length = next() % 90;
    for (let i = 0; i < length; i++) text += alphabet[next() % alphabet.length];
    if (round % 2 === 0) text = `/a ${text}`;
    const result = parseCell(text);
    expect("ok" in result || "err" in result).toBe(true);
    if ("ok" in result) {
      expect(result.ok.address.startsWith("/")).toBe(true);
      expect(result.ok.args.length).toBeLessThanOrEqual(16);
    }
  }
});
