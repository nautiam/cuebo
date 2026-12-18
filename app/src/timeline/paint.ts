import type { Marker } from "./cueGeometry";
import type { Tick } from "./ruler";
import type { SampleLine } from "./sampleWindows";

export interface Theme {
  background: string;
  panel: string;
  border: string;
  text: string;
  textDim: string;
  font: string;
}

export function readTheme(element: Element): Theme {
  const style = getComputedStyle(element);
  const token = (name: string) => style.getPropertyValue(name).trim();
  return {
    background: token("--bg"),
    panel: token("--panel"),
    border: token("--border"),
    text: token("--text"),
    textDim: token("--text-dim"),
    font: `${token("--text-xs")} ${token("--font-mono")}`,
  };
}

/** Sizes the backing store for the pixel density and returns a context drawing in CSS pixels. */
export function prepare(
  canvas: HTMLCanvasElement,
  width: number,
  height: number,
  pixelRatio: number,
): CanvasRenderingContext2D | null {
  const context = canvas.getContext("2d");
  if (!context) return null;
  const w = Math.max(1, Math.round(width * pixelRatio));
  const h = Math.max(1, Math.round(height * pixelRatio));
  if (canvas.width !== w) canvas.width = w;
  if (canvas.height !== h) canvas.height = h;
  context.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
  context.clearRect(0, 0, width, height);
  return context;
}

export function paintRuler(
  context: CanvasRenderingContext2D,
  height: number,
  ticks: Tick[],
  theme: Theme,
): void {
  context.font = theme.font;
  context.textBaseline = "middle";
  for (const tick of ticks) {
    const x = Math.round(tick.x);
    context.fillStyle = tick.major ? theme.textDim : theme.border;
    context.fillRect(x, tick.major ? 0 : height - 5, 1, tick.major ? height : 5);
    if (tick.label) {
      context.fillStyle = theme.textDim;
      context.fillText(tick.label, x + 5, height / 2 - 1);
    }
  }
}

export interface WaveformShape {
  width: number;
  height: number;
  pixelRatio: number;
  /** Interleaved min and max, one pair for each device pixel column. */
  columns: Float32Array;
  /** Where the audio starts and ends, in CSS pixels; outside it is pre-roll or nothing. */
  audioStartX: number;
  audioEndX: number;
  color: string;
  /** Drawn in place of the columns when every sample is wider than a device pixel. */
  line?: SampleLine | null;
}

export function paintWaveform(
  context: CanvasRenderingContext2D,
  shape: WaveformShape,
  theme: Theme,
): void {
  const { width, height, pixelRatio, columns } = shape;
  const start = Math.min(Math.max(shape.audioStartX, 0), width);
  const end = Math.min(Math.max(shape.audioEndX, 0), width);
  if (start > 0) {
    context.fillStyle = theme.panel;
    context.fillRect(0, 0, start, height);
    context.fillStyle = theme.border;
    context.fillRect(Math.round(start) - 1, 0, 1, height);
  }

  const middle = height / 2;
  context.fillStyle = theme.border;
  context.fillRect(start, Math.round(middle), end - start, 1 / pixelRatio);

  const reach = middle - 2;
  if (shape.line) {
    paintLine(context, shape.line, middle, reach, shape.color);
    return;
  }
  const column = 1 / pixelRatio;
  context.fillStyle = shape.color;
  context.beginPath();
  for (let i = 0; i * 2 < columns.length; i++) {
    const min = columns[i * 2] ?? 0;
    const max = columns[i * 2 + 1] ?? 0;
    if (min === 0 && max === 0) continue;
    const top = middle - max * reach;
    context.rect(i * column, top, column, Math.max(middle - min * reach - top, column));
  }
  context.fill();
}

function paintLine(
  context: CanvasRenderingContext2D,
  { firstX, stepX, values }: SampleLine,
  middle: number,
  reach: number,
  color: string,
): void {
  context.strokeStyle = color;
  context.lineWidth = 1;
  context.beginPath();
  for (let i = 0; i < values.length; i++) {
    const x = firstX + i * stepX;
    const y = middle - (values[i] ?? 0) * reach;
    if (i === 0) context.moveTo(x, y);
    else context.lineTo(x, y);
  }
  context.stroke();
}

export interface PinLink {
  left: number;
  width: number;
  color: string;
}

export interface PinScene {
  height: number;
  pixelRatio: number;
  /** In x order, as `markers` gives them. */
  pins: readonly Marker[];
  links: readonly PinLink[];
}

const PIN_HEAD_PX = 14;
const PIN_WIDTH_PX = 11;
const PIN_EDGE_PX = 2;
const LINK_TOP_PX = 6;

export function paintPins(
  context: CanvasRenderingContext2D,
  scene: PinScene,
  theme: Pick<Theme, "text">,
): void {
  context.globalAlpha = 0.6;
  for (const link of scene.links) {
    context.fillStyle = link.color;
    context.fillRect(link.left, LINK_TOP_PX, link.width, 2);
  }
  context.globalAlpha = 1;
  // A selected pin stays in sight over the pins it overlaps.
  for (const pin of scene.pins) if (!pin.selected) paintPin(context, pin, scene, theme.text);
  for (const pin of scene.pins) if (pin.selected) paintPin(context, pin, scene, theme.text);
}

function paintPin(
  context: CanvasRenderingContext2D,
  pin: Marker,
  { height, pixelRatio }: PinScene,
  edge: string,
): void {
  const x = Math.round(pin.x * pixelRatio) / pixelRatio;
  context.fillStyle = pin.color;
  if (pin.fadeWidthPx > 0) {
    context.globalAlpha = 0.25;
    context.beginPath();
    context.moveTo(x, PIN_HEAD_PX);
    context.lineTo(x + pin.fadeWidthPx, height);
    context.lineTo(x, height);
    context.closePath();
    context.fill();
  }
  context.globalAlpha = pin.selected ? 1 : 0.85;
  context.fillRect(x, 0, pin.selected ? 2 : 1, height);
  context.globalAlpha = 1;

  const left = x - 5;
  headPath(context, left);
  if (!pin.selected) {
    context.fill();
    return;
  }
  // As the inset shadow did: an edge of text colour inside the head's outline.
  context.fillStyle = edge;
  context.fill();
  context.save();
  context.clip();
  context.fillStyle = pin.color;
  context.fillRect(
    left + PIN_EDGE_PX,
    PIN_EDGE_PX,
    PIN_WIDTH_PX - 2 * PIN_EDGE_PX,
    PIN_HEAD_PX - 2 * PIN_EDGE_PX,
  );
  context.restore();
}

/** An 11 by 14 px tab with rounded top corners, pointing down at the line. */
function headPath(context: CanvasRenderingContext2D, left: number): void {
  const right = left + PIN_WIDTH_PX;
  const shoulder = PIN_HEAD_PX * 0.64;
  context.beginPath();
  context.moveTo(left, 2);
  context.arcTo(left, 0, left + 2, 0, 2);
  context.lineTo(right - 2, 0);
  context.arcTo(right, 0, right, 2, 2);
  context.lineTo(right, shoulder);
  context.lineTo(left + PIN_WIDTH_PX / 2, PIN_HEAD_PX);
  context.lineTo(left, shoulder);
  context.closePath();
}
