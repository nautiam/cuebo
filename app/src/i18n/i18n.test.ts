import { expect, test } from "vitest";
import en from "./en.json";
import { initI18n, resolveLanguage } from "./index";
import vi from "./vi.json";

type Tree = { [key: string]: string | Tree };

function flatten(tree: Tree, prefix = ""): Map<string, string> {
  const out = new Map<string, string>();
  for (const [key, value] of Object.entries(tree)) {
    const path = prefix ? `${prefix}.${key}` : key;
    if (typeof value === "string") out.set(path, value);
    else for (const [k, v] of flatten(value, path)) out.set(k, v);
  }
  return out;
}

const enFlat = flatten(en);
const viFlat = flatten(vi);

test("en and vi have exactly the same keys", () => {
  expect([...viFlat.keys()].sort()).toEqual([...enFlat.keys()].sort());
});

test("vi keeps trade terms in English", () => {
  const terms = ["Track", "Offset", "Pre-roll", "Frame rate", "Timecode", "Cue"];
  const broken: string[] = [];
  for (const [key, english] of enFlat) {
    for (const term of terms) {
      const used = new RegExp(`\\b${term}s?\\b`, "i").test(english);
      if (used && !viFlat.get(key)?.toLowerCase().includes(term.toLowerCase())) {
        broken.push(`${key}: ${term}`);
      }
    }
  }
  expect(broken).toEqual([]);
});

test("language follows the setting, then the OS, then en", () => {
  expect(resolveLanguage("vi", "en-US")).toBe("vi");
  expect(resolveLanguage("en", "vi-VN")).toBe("en");
  expect(resolveLanguage(null, "vi-VN")).toBe("vi");
  expect(resolveLanguage(null, "vi")).toBe("vi");
  expect(resolveLanguage(null, "fr-FR")).toBe("en");
  expect(resolveLanguage(null, "")).toBe("en");
});

test("the page says which language it is in, so a screen reader reads it in that voice", async () => {
  const i18n = initI18n("vi");
  expect(document.documentElement.lang).toBe("vi");
  await i18n.changeLanguage("en");
  expect(document.documentElement.lang).toBe("en");
  initI18n("vi");
  expect(document.documentElement.lang).toBe("vi");
  await i18n.changeLanguage("en");
});
