import { useTranslation } from "react-i18next";
import { useDocument } from "../document/store";
import { useEngineStatus } from "../transport/engineStatus";

/** What is wrong with the timecode coming in, in words; null when nothing is. */
export function useTimecodeInProblem(): string | null {
  const { t } = useTranslation();
  const incoming = useEngineStatus((state) => state.status?.timecodeIn ?? null);
  const trackRate = useDocument(
    (state) => state.document.tracks.find((one) => one.id === state.selectedTrackId)?.frameRate,
  );
  const otherName = useDocument(
    (state) => state.document.tracks.find((one) => one.id === incoming?.otherTrackId)?.name,
  );
  if (!incoming?.problem) return null;
  return t(`timecodeIn.problem.${incoming.problem}`, {
    incoming: incoming.rate ?? "?",
    track: trackRate ?? "?",
    name: otherName ?? "?",
  });
}
