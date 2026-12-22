export type TextResult<T> = { ok: true; value: T } | { ok: false; error: "format" | "range" };

export interface Fade {
  fadeUp: number | null;
  fadeDown: number | null;
  fadeToNext: boolean;
}

export const NO_FADE: Fade = { fadeUp: null, fadeDown: null, fadeToNext: false };
export const MAX_FADE_SECONDS = 3600;

const NUMBER = /^(\d{1,5})(?:\.(\d{1,3}))?$/;
const SECONDS = /^\d+(?:[.,]\d+)?$/;

function normalised(match: RegExpExecArray): string {
  const [, whole = "", decimals] = match;
  const head = whole.replace(/^0+(?=\d)/, "");
  return decimals === undefined ? head : `${head}.${decimals}`;
}

export function parseCueNumber(text: string): TextResult<string | null> {
  const trimmed = text.trim();
  if (trimmed === "") return { ok: true, value: null };
  const match = NUMBER.exec(trimmed);
  if (!match) return { ok: false, error: "format" };
  return { ok: true, value: normalised(match) };
}

export function parseRenumber(text: string): { start: string; step: string } | null {
  const [first = "", second = "", ...rest] = text.replace(/\s+/g, "").split("+");
  const start = NUMBER.exec(first);
  const step = NUMBER.exec(second);
  if (rest.length > 0 || !start || !step || Number(second) === 0) return null;
  return { start: normalised(start), step: normalised(step) };
}

function decimalsOf(text: string): number {
  const dot = text.indexOf(".");
  return dot < 0 ? 0 : text.length - dot - 1;
}

// Whole-number arithmetic: 9.8 + 0.1 + 0.1 must be "10", not "9.999999999999998".
export function numberSeries(start: string, step: string, count: number): string[] {
  const decimals = Math.max(decimalsOf(start), decimalsOf(step));
  const scale = 10 ** decimals;
  const first = Math.round(Number(start) * scale);
  const stride = Math.round(Number(step) * scale);
  return Array.from({ length: count }, (_, index) => {
    const value = first + index * stride;
    const whole = Math.floor(value / scale);
    const rest = String(value % scale)
      .padStart(decimals, "0")
      .replace(/0+$/, "");
    return rest === "" || decimals === 0 ? String(whole) : `${whole}.${rest}`;
  });
}

export function parseSeconds(text: string): TextResult<number | null> {
  const trimmed = text.trim();
  if (trimmed === "") return { ok: true, value: null };
  if (!SECONDS.test(trimmed)) return { ok: false, error: "format" };
  const value = Number(trimmed.replace(",", "."));
  if (value > MAX_FADE_SECONDS) return { ok: false, error: "range" };
  return { ok: true, value: Math.round(value * 1000) / 1000 };
}

export function parseFade(text: string): TextResult<Fade> {
  const trimmed = text.trim();
  if (trimmed === "") return { ok: true, value: NO_FADE };
  if (trimmed === "+")
    return { ok: true, value: { fadeUp: null, fadeDown: null, fadeToNext: true } };
  const parts = trimmed.split("/");
  if (parts.length > 2) return { ok: false, error: "format" };
  const up = parseSeconds(parts[0] ?? "");
  if (!up.ok) return up;
  const down = parseSeconds(parts[1] ?? "");
  if (!down.ok) return down;
  if (up.value === null && down.value === null) return { ok: false, error: "format" };
  return { ok: true, value: { fadeUp: up.value, fadeDown: down.value, fadeToNext: false } };
}

export function formatSeconds(seconds: number): string {
  return String(Math.round(seconds * 1000) / 1000);
}

export function formatFade(fade: Fade): string {
  if (fade.fadeToNext) return "+";
  const up = fade.fadeUp === null ? "" : formatSeconds(fade.fadeUp);
  return fade.fadeDown === null ? up : `${up}/${formatSeconds(fade.fadeDown)}`;
}

const LINE_BREAK = /\r\n|[\r\n]/g;

export const hasLineBreak = (text: string): boolean => /[\r\n]/.test(text);

/** The text on one line: each line break, CR LF included, becomes a space. */
export const oneLine = (text: string): string => text.replace(LINE_BREAK, " ");

/** Lower case, without accents and with đ as d, so a search for "dao cu" finds "Đạo cụ". */
export const foldText = (text: string): string =>
  text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "").replaceAll("đ", "d");
