import type { TFunction } from "i18next";
import { type CellResult, parseCell } from "./syntax";

type Failure = Extract<CellResult, { err: unknown }>["err"];

/** What is wrong with a cell, in words, and where: the place is counted from 1 for a person. */
export function describeCellError(t: TFunction, error: Failure): string {
  return t("osc.problem", { at: error.at + 1, message: t(`osc.errors.${error.kind}`) });
}

/** The words for a cell that does not read, or null when it reads or is empty. */
export function cellProblem(t: TFunction, text: string): string | null {
  if (text.trim() === "") return null;
  const result = parseCell(text);
  return "err" in result ? describeCellError(t, result.err) : null;
}
