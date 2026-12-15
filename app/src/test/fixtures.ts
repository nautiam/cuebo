import { readFileSync } from "node:fs";
import { resolve } from "node:path";

/** Reads a file from the repository's `fixtures/` folder; tests run with `app/` as cwd. */
export function readFixture(name: string): string {
  return readFileSync(resolve(process.cwd(), "../fixtures", name), "utf8");
}
