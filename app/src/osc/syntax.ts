// The text of an OSC cell, read as crates/osc/src/syntax.rs reads it. Both are tested on the
// same fixtures/osc-vectors.json, so what is red here is sent there, and the other way round.

/** The longest cell, in code points. */
export const MAX_CELL_CHARS = 512;
const MAX_ADDRESS = 256;
const MAX_STRING = 256;
const MAX_ARGS = 16;
const MAX_PACKET = 1024;

export type CellErrorKind =
  | "TooLong"
  | "Empty"
  | "UnclosedName"
  | "EmptyName"
  | "MissingAddress"
  | "BadAddress"
  | "AddressTooLong"
  | "TooManyArgs"
  | "UnclosedString"
  | "BadEscape"
  | "TextAfterString"
  | "StrayQuote"
  | "StringTooLong"
  | "NulChar"
  | "BadNumber"
  | "NumberOutOfRange"
  | "PacketTooLong";

export type OscArg =
  | { type: "i" | "f"; value: number }
  | { type: "s"; value: string }
  | { type: "T"; value: true }
  | { type: "F"; value: false };

export type CellResult =
  | { ok: { name: string | null; address: string; args: OscArg[] } }
  | { err: { at: number; kind: CellErrorKind } };

// The characters Rust's `char::is_whitespace` accepts. `\s` is not the same: it has U+FEFF and
// lacks U+0085.
const SPACES = new Set([
  0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x20, 0x85, 0xa0, 0x1680, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000,
]);
export const isSpace = (char: string | undefined): boolean => {
  if (char === undefined) return false;
  const code = char.codePointAt(0) ?? 0;
  return SPACES.has(code) || (code >= 0x2000 && code <= 0x200a);
};

export function trimSpace(text: string): string {
  const chars = Array.from(text);
  let from = 0;
  let to = chars.length;
  while (from < to && isSpace(chars[from])) from++;
  while (to > from && isSpace(chars[to - 1])) to--;
  return chars.slice(from, to).join("");
}

/** Bytes of `text` in UTF-8. */
export function utf8Length(text: string): number {
  let bytes = 0;
  for (const char of text) {
    const code = char.codePointAt(0) ?? 0;
    bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return bytes;
}

/** Whether a text is short enough for a cell; a longer one is not stored. */
export function fitsCell(text: string): boolean {
  // A code point is at most two UTF-16 units, so a text this long cannot be 512 of them.
  if (text.length > 2 * MAX_CELL_CHARS) return false;
  let count = 0;
  for (const _ of text) count++;
  return count <= MAX_CELL_CHARS;
}

class Refused {
  constructor(
    readonly at: number,
    readonly kind: CellErrorKind,
  ) {}
}

const refuse = (at: number, kind: CellErrorKind): never => {
  throw new Refused(at, kind);
};

const skip = (chars: string[], from: number): number => {
  let at = from;
  while (isSpace(chars[at])) at++;
  return at;
};

const wordEnd = (chars: string[], from: number): number => {
  let at = from;
  while (at < chars.length && !isSpace(chars[at])) at++;
  return at;
};

/** Reads the text of an OSC cell. It never throws, whatever the text. */
export function parseCell(text: string): CellResult {
  try {
    return { ok: read(text) };
  } catch (error) {
    if (error instanceof Refused) return { err: { at: error.at, kind: error.kind } };
    throw error;
  }
}

function read(text: string) {
  // Refused before it is split: the text may be any size.
  if (text.length > 2 * MAX_CELL_CHARS) return refuse(MAX_CELL_CHARS, "TooLong");
  const chars = Array.from(text);
  if (chars.length > MAX_CELL_CHARS) return refuse(MAX_CELL_CHARS, "TooLong");
  let at = skip(chars, 0);
  if (at === chars.length) return refuse(0, "Empty");
  let name: string | null = null;
  if (chars[at] === "[") {
    const open = at;
    const close = chars.indexOf("]", open + 1);
    if (close < 0) return refuse(open, "UnclosedName");
    const inner = trimSpace(chars.slice(open + 1, close).join(""));
    if (inner === "") return refuse(open, "EmptyName");
    name = inner;
    at = skip(chars, close + 1);
    if (at === chars.length) return refuse(chars.length, "MissingAddress");
  }
  const end = wordEnd(chars, at);
  const address = readAddress(chars.slice(at, end), at);
  const args: OscArg[] = [];
  at = end;
  for (;;) {
    at = skip(chars, at);
    if (at === chars.length) break;
    if (args.length === MAX_ARGS) return refuse(at, "TooManyArgs");
    if (chars[at] === '"') {
      const [value, next] = readQuoted(chars, at);
      args.push({ type: "s", value });
      at = next;
    } else {
      const stop = wordEnd(chars, at);
      args.push(readWord(chars.slice(at, stop), at));
      at = stop;
    }
  }
  if (packetLength(address, args) > MAX_PACKET) return refuse(0, "PacketTooLong");
  return { name, address, args };
}

function readAddress(word: string[], start: number): string {
  if (word[0] !== "/") return refuse(start, "BadAddress");
  const nul = word.indexOf("\0");
  if (nul >= 0) return refuse(start + nul, "NulChar");
  const address = word.join("");
  if (utf8Length(address) > MAX_ADDRESS) return refuse(start, "AddressTooLong");
  return address;
}

function readQuoted(chars: string[], open: number): [string, number] {
  let out = "";
  let at = open + 1;
  for (;;) {
    const char = chars[at];
    if (char === undefined) return refuse(open, "UnclosedString");
    if (char === '"') {
      const next = at + 1;
      // A quote ends the string only at the end of a word.
      if (next < chars.length && !isSpace(chars[next])) return refuse(next, "TextAfterString");
      if (utf8Length(out) > MAX_STRING) return refuse(open, "StringTooLong");
      return [out, next];
    }
    if (char === "\\") {
      const follow = chars[at + 1];
      if (follow !== '"' && follow !== "\\") return refuse(at, "BadEscape");
      out += follow;
      at += 2;
    } else if (char === "\0") {
      return refuse(at, "NulChar");
    } else {
      out += char;
      at += 1;
    }
  }
}

function readWord(token: string[], start: number): OscArg {
  const nul = token.indexOf("\0");
  if (nul >= 0) return refuse(start + nul, "NulChar");
  const quote = token.indexOf('"');
  if (quote >= 0) return refuse(start + quote, "StrayQuote");
  const text = token.join("");
  if (text === "true") return { type: "T", value: true };
  if (text === "false") return { type: "F", value: false };
  // A word that starts like a number must be one: a typo in a number is not sent as a string.
  if (/^[+-]?(?:[0-9]|\.[0-9])/.test(text)) return readNumber(text, start);
  if (utf8Length(text) > MAX_STRING) return refuse(start, "StringTooLong");
  return { type: "s", value: text };
}

const INT_MAX = 2n ** 31n - 1n;
const INT_MIN = -(2n ** 31n);

function readNumber(text: string, start: number): OscArg {
  const body = text.startsWith("-") ? text.slice(1) : text;
  const point = body.indexOf(".");
  const whole = point < 0 ? body : body.slice(0, point);
  const fraction = point < 0 ? null : body.slice(point + 1);
  const digits = (part: string) => /^[0-9]+$/.test(part);
  if (!digits(whole) || (fraction !== null && !digits(fraction))) {
    return refuse(start, "BadNumber");
  }
  if (fraction === null) {
    const value = BigInt(text);
    if (value > INT_MAX || value < INT_MIN) return refuse(start, "NumberOutOfRange");
    return { type: "i", value: Number(value) };
  }
  const value = Math.fround(Number(text));
  if (!Number.isFinite(value)) return refuse(start, "NumberOutOfRange");
  return { type: "f", value };
}

/** The bytes of the packet the cell would be written as, to check it against the limit. */
function packetLength(address: string, args: OscArg[]): number {
  const padded = (length: number) => (length + 4) & ~3;
  let length = padded(utf8Length(address)) + padded(1 + args.length);
  for (const arg of args) {
    if (arg.type === "i" || arg.type === "f") length += 4;
    else if (arg.type === "s") length += padded(utf8Length(arg.value));
  }
  return length;
}
