import type { TFunction } from "i18next";

const UNITS = { hour: "hours", minute: "minutes", second: "seconds" } as const;

// The engine says what went wrong in English only, so its words are matched here
// (crates/engine: pcm_cache.rs, engine.rs, media.rs). An unknown one gets the plain notice.
const REASONS: [RegExp, string][] = [
  [/^not enough disk space for the cache/, "mediaDiskFull"],
  [
    /^the file does not give its length and is longer than (\d+) (hour|minute|second)s?\b/,
    "mediaNoLength",
  ],
  [/^longer than (\d+) (hour|minute|second)s?$/, "mediaTooLong"],
  [/^the cache could not be read|^the cache just made does not read back/, "mediaCacheRead"],
  [/^the cache file is too large for the disk/, "mediaCacheTooLarge"],
  [
    /^the cache could not be written|^no name is free for a temp file|^there is no cache folder/,
    "mediaCacheWrite",
  ],
];

export function mediaProblemText(message: string, t: TFunction): string {
  for (const [pattern, key] of REASONS) {
    const found = pattern.exec(message);
    if (!found) continue;
    const [, count, unit] = found;
    const limit = unit
      ? t(`transport.${UNITS[unit as keyof typeof UNITS]}`, { count: Number(count) })
      : undefined;
    return t(`transport.${key}`, { limit });
  }
  return t("transport.media");
}
