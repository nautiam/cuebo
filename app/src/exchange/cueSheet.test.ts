import { beforeAll, expect, test } from "vitest";
import type { Cue, ProjectDocument } from "../backend/port";
import { initI18n } from "../i18n";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { cueSheetHtml } from "./cueSheet";
import { exportFiles } from "./exportRows";

beforeAll(() => {
  initI18n("en");
});

function build(names: string[], cues: (doc: ProjectDocument) => Cue[]): ProjectDocument {
  const base = sampleProject(names.map((_, i) => `/m/${i}.wav`));
  const tracks = base.tracks.map((track, i) => ({ ...track, name: names[i] ?? track.name }));
  const doc = { ...base, tracks };
  return { ...doc, cues: cues(doc) };
}

const ids = (doc: ProjectDocument) => doc.tracks.map((track) => track.id);
const types = (doc: ProjectDocument) => doc.cueTypes.map((type) => type.id);
const at = new Date(2026, 11, 22, 9, 5);

function parse(text: string) {
  return new DOMParser().parseFromString(text, "text/html");
}

const cells = (row: Element) => [...row.querySelectorAll("td")].map((cell) => cell.textContent);

test("the sheet names the project, track, rate, offset and export time, with the six columns", () => {
  const doc = build(["Opening"], (d) => [
    cueOf(d, "a", 60, 0, { label: "House out", number: "1", fadeUp: 1, fadeDown: 2, note: "a\nb" }),
  ]);
  const [track] = doc.tracks;
  if (track) track.offsetFrames = 3600 * 30;
  const { text, cues } = cueSheetHtml(doc, ids(doc), types(doc), "Show", at);
  expect(cues).toBe(1);
  expect(text.startsWith("<!DOCTYPE html>")).toBe(true);
  const page = parse(text);
  expect(page.querySelector("h1")?.textContent).toBe("Show");
  expect(page.body.textContent).toContain("2026-12-22 09:05");
  const section = page.querySelector("section");
  expect(section?.querySelector("h2")?.textContent).toBe("Opening");
  expect(section?.textContent).toContain("30 FPS");
  expect(section?.textContent).toContain("01:00:00:00");
  const head = [...(section?.querySelectorAll("th") ?? [])].map((cell) => cell.textContent);
  expect(head).toEqual(["TIME", "CUE", "CUE TYPE", "LABEL", "FADE", "NOTE"]);
  const [row] = section?.querySelectorAll("tbody tr") ?? [];
  expect(row && cells(row)).toEqual(["01:00:02:00", "1", "Lighting", "House out", "1/2", "a\nb"]);
  expect(row?.querySelector(".swatch")?.getAttribute("style")).toContain(doc.cueTypes[0]?.color);
});

test("print rules: A4 portrait, repeated header, rows kept whole, a page per track", () => {
  const doc = build(["A"], (d) => [cueOf(d, "a", 1)]);
  const { text } = cueSheetHtml(doc, ids(doc), types(doc), "Show", at);
  for (const rule of [
    "size: A4 portrait",
    "display: table-header-group",
    "break-inside: avoid",
    "break-before: page",
    "white-space: pre-wrap",
    "font-size: 11pt",
  ]) {
    expect(text).toContain(rule);
  }
  expect(text).not.toMatch(/https?:|<link|<script/);
});

test("label and note cells wrap a long unbroken word instead of widening the page", () => {
  const doc = build(["A"], (d) => [cueOf(d, "a", 1, 0, { label: "x", note: "y" })]);
  const { text } = cueSheetHtml(doc, ids(doc), types(doc), "Show", at);
  const rule = text.match(/([^}]*)\{[^}]*overflow-wrap: anywhere/)?.[1] ?? "";
  expect(rule.split(",").map((selector) => selector.trim())).toEqual([".label", ".note"]);
  const [row] = parse(text).querySelectorAll("tbody tr");
  const classes = [...(row?.querySelectorAll("td") ?? [])].map((cell) => cell.className);
  expect(classes).toEqual(["time", "", "", "label", "", "note"]);
});

test("rows follow time, then type order, and only chosen tracks and types are listed", () => {
  const doc = build(["A", "B"], (d) => [
    cueOf(d, "late", 90, 0, { label: "late" }, 0),
    cueOf(d, "sound", 30, 1, { label: "sound" }, 0),
    cueOf(d, "early", 30, 0, { label: "early" }, 0),
    cueOf(d, "other", 10, 0, { label: "other" }, 1),
  ]);
  const page = parse(cueSheetHtml(doc, [...ids(doc)].reverse(), types(doc), "Show", at).text);
  const sections = [...page.querySelectorAll("section")];
  expect(sections.map((section) => section.querySelector("h2")?.textContent)).toEqual(["A", "B"]);
  const labels = (section: Element | undefined) =>
    [...(section?.querySelectorAll("tbody tr") ?? [])].map((row) => cells(row)[3]);
  expect(labels(sections[0])).toEqual(["early", "sound", "late"]);
  expect(labels(sections[1])).toEqual(["other"]);
  const one = cueSheetHtml(doc, [ids(doc)[0] ?? ""], [types(doc)[1] ?? ""], "Show", at);
  expect(one.cues).toBe(1);
  expect(parse(one.text).querySelectorAll("section")).toHaveLength(1);
});

test("a track without chosen cues gets no section", () => {
  const doc = build(["A", "B"], (d) => [cueOf(d, "a", 1, 0, {}, 1)]);
  const page = parse(cueSheetHtml(doc, ids(doc), types(doc), "Show", at).text);
  expect([...page.querySelectorAll("h2")].map((h) => h.textContent)).toEqual(["B"]);
});

test("<script> and & in user text are written as text", () => {
  const doc = build(["<b>T</b>"], (d) => [
    cueOf(d, "a", 1, 0, { label: "<script>alert(1)</script> & go", note: '"x" & <y>' }),
  ]);
  const { text } = cueSheetHtml(doc, ids(doc), types(doc), "R&D <show>", at);
  expect(text).not.toContain("<script>");
  expect(text).toContain("&lt;script&gt;alert(1)&lt;/script&gt; &amp; go");
  const page = parse(text);
  expect(page.querySelector("script")).toBeNull();
  expect(page.querySelector("title")?.textContent).toBe("R&D <show>");
  expect(page.querySelector("h2")?.textContent).toBe("<b>T</b>");
  const [row] = page.querySelectorAll("tbody tr");
  expect(row && cells(row)[3]).toBe("<script>alert(1)</script> & go");
  expect(row && cells(row)[5]).toBe('"x" & <y>');
});

test("a type colour that is not a hex colour is left out of the swatch", () => {
  const base = build(["A"], (d) => [cueOf(d, "a", 1)]);
  const doc = {
    ...base,
    cueTypes: base.cueTypes.map((type) => ({ ...type, color: "red;background:url(x)" })),
  };
  const { text } = cueSheetHtml(doc, ids(doc), types(doc), "Show", at);
  expect(text).not.toContain("url(");
});

test("the export writes one sheet named after the project, or one per track", () => {
  const doc = build(["One", "Two"], (d) => [
    cueOf(d, "a", 1, 0, {}, 0),
    cueOf(d, "b", 1, 0, {}, 1),
  ]);
  const options = { format: "html" as const, trackIds: ids(doc), typeIds: types(doc) };
  const [one, ...rest] = exportFiles(doc, { ...options, perTrack: false }, "Show", at);
  expect(rest).toEqual([]);
  expect(one).toMatchObject({ fileName: "Show - cue sheet.html", cues: 2 });
  expect(one?.text).toContain("<h2>Two</h2>");
  const names = exportFiles(doc, { ...options, perTrack: true }, "Show", at).map(
    (file) => file.fileName,
  );
  expect(names).toEqual(["Show - 01 One - cue sheet.html", "Show - 02 Two - cue sheet.html"]);
  expect(exportFiles(doc, { ...options, typeIds: [], perTrack: false }, "Show", at)).toEqual([]);
});
