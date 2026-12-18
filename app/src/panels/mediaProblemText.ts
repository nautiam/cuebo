import type { TFunction } from "i18next";
import type { EngineStatus, MediaReason } from "../backend/port";

const KEYS: Record<MediaReason, string> = {
  noAudio: "mediaNoAudio",
  diskFull: "mediaDiskFull",
  tooLong: "mediaTooLong",
  noLength: "mediaNoLength",
  cacheRead: "mediaCacheRead",
  cacheTooLarge: "mediaCacheTooLarge",
  cacheWrite: "mediaCacheWrite",
};

function durationText(seconds: number, t: TFunction): string {
  if (seconds % 3600 === 0) return t("transport.hours", { count: seconds / 3600 });
  if (seconds % 60 === 0) return t("transport.minutes", { count: seconds / 60 });
  return t("transport.seconds", { count: seconds });
}

export function mediaProblemText(
  problem: NonNullable<EngineStatus["problem"]>,
  t: TFunction,
): string {
  if (!problem.reason) return t("transport.media");
  const limit =
    problem.limitSeconds === undefined ? undefined : durationText(problem.limitSeconds, t);
  return t(`transport.${KEYS[problem.reason]}`, { limit });
}
