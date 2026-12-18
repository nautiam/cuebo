import { useRef } from "react";
import { CueLayer, type CueLayerProps, type CuePins, pinEvents } from "../timeline/CueLayer";

/** The pin layer over a stand-in for the waveform, wired as the timeline wires it. */
export function Wave(
  props: Omit<CueLayerProps, "pins" | "height" | "pixelRatio"> & {
    onMiss?(): void;
    pixelRatio?: number;
  },
) {
  const { onMiss = () => {}, pixelRatio = 1, ...layer } = props;
  const pins = useRef<CuePins>(null);
  return (
    <div data-testid="wave" {...pinEvents(pins, onMiss)}>
      <CueLayer {...layer} height={216} pixelRatio={pixelRatio} pins={pins} />
    </div>
  );
}
