import type { ProjectDocument } from "./model";

export const TRACK_COLORS = [
  "#4C8DFF",
  "#2CC6A0",
  "#F2B33D",
  "#F2736B",
  "#A47CF0",
  "#5CC8E8",
  "#9BCB5A",
  "#E88BC4",
] as const;

// Names stay English in every language: they are exported to lighting consoles.
export const DEFAULT_CUE_TYPES: readonly { name: string; color: string }[] = [
  { name: "Lighting", color: "#F2B33D" },
  { name: "Sound", color: "#4C8DFF" },
  { name: "Video", color: "#A47CF0" },
  { name: "Pyro", color: "#F2736B" },
  { name: "Choreo", color: "#2CC6A0" },
  { name: "Notes", color: "#B8C0CC" },
  { name: "Standby", color: "#E88BC4" },
];

const DEFAULT_TYPE_COLORS = DEFAULT_CUE_TYPES.map((type) => type.color);

export const CUE_TYPE_COLORS: readonly string[] = [
  ...DEFAULT_TYPE_COLORS,
  ...TRACK_COLORS.filter((color) => !DEFAULT_TYPE_COLORS.includes(color)),
];

export function newProject(newId: () => string): ProjectDocument {
  return {
    tracks: [],
    cueTypes: DEFAULT_CUE_TYPES.map((type) => ({
      id: newId(),
      name: type.name,
      color: type.color,
      hidden: false,
      locked: false,
    })),
    cues: [],
  };
}
