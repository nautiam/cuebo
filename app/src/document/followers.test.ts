import { expect, test } from "vitest";
import { growth } from "../test/scaling";
import {
  addCues,
  moveCues,
  removeCues,
  setCueTrigger,
  setCueTriggerDelay,
  updateCue,
} from "./cues";
import { followerGaps, resolveFollowers } from "./followers";
import type { Cue, ProjectDocument, Track, Trigger } from "./model";
import { setTrackTiming } from "./tracks";

const track: Track = {
  id: "t1",
  name: "t1",
  color: "#4C8DFF",
  media: { main: null, aux1: null, aux2: null },
  frameRate: "30",
  offsetFrames: 0,
  ltcChannels: [],
  preRollSeconds: 0,
  endOfTrack: null,
  hiddenCueTypes: [],
};

const withPrevious = (delaySeconds: number): Trigger => ({ kind: "withPrevious", delaySeconds });
const afterPrevious = (delaySeconds: number): Trigger => ({ kind: "afterPrevious", delaySeconds });

function cue(id: string, frame: number, more: Partial<Cue> = {}): Cue {
  return {
    id,
    trackId: "t1",
    frame,
    typeId: "light",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
    ...more,
  };
}

function doc(cues: Cue[]): ProjectDocument {
  return {
    tracks: [track],
    cueTypes: [
      { id: "light", name: "Lighting", color: "#F2B33D", hidden: false, locked: false, osc: "" },
      { id: "sound", name: "Sound", color: "#2CC6A0", hidden: false, locked: false, osc: "" },
    ],
    cues,
    cueTypeVisibility: "perTrack",
  };
}

const settled = (cues: Cue[]) => {
  const start = doc(cues);
  return resolveFollowers(start, start);
};

const at = (d: ProjectDocument, id: string) => d.cues.find((one) => one.id === id);
const frameOf = (d: ProjectDocument, id: string) => at(d, id)?.frame;

/** Ids of the cues of one type, in frame order. */
const order = (d: ProjectDocument, typeId = "light") =>
  d.cues
    .filter((one) => one.typeId === typeId)
    .sort((a, b) => a.frame - b.frame)
    .map((one) => one.id);

test("with_previous_follows_the_anchor", () => {
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  expect(frameOf(start, "B")).toBe(115);
  const moved = moveCues(start, ["A"], 30, null);
  expect(frameOf(resolveFollowers(start, moved), "B")).toBe(145);
});

test("after_previous_waits_for_the_longer_fade", () => {
  const start = settled([
    cue("A", 100, { fadeUp: 1, fadeDown: 2 }),
    cue("B", 175, { trigger: afterPrevious(0.5) }),
  ]);
  expect(frameOf(start, "B")).toBe(175);
  const longer = updateCue(start, "A", { fadeDown: 3 });
  expect(frameOf(resolveFollowers(start, longer), "B")).toBe(205);
  const toNext = updateCue(start, "A", { fadeToNext: true });
  expect(frameOf(resolveFollowers(start, toNext), "B")).toBe(115);
});

test("anchor_is_the_previous_cue_of_the_same_type", () => {
  const start = settled([
    cue("A", 100),
    cue("X", 110, { typeId: "sound" }),
    cue("B", 115, { trigger: withPrevious(0.5) }),
  ]);
  expect(frameOf(start, "B")).toBe(115);
  const moved = resolveFollowers(start, moveCues(start, ["A"], 30, null));
  expect(frameOf(moved, "B")).toBe(145);
  expect(frameOf(moved, "X")).toBe(110);
});

test("a_follower_stops_one_frame_short_of_the_next_cue", () => {
  const start = settled([
    cue("A", 100),
    cue("B", 150, { trigger: withPrevious(10) }),
    cue("C", 200),
  ]);
  expect(frameOf(start, "B")).toBe(199);
});

test("packed_followers_stay_one_frame_apart", () => {
  const followers = ["f1", "f2", "f3", "f4", "f5"];
  const start = settled([
    cue("P", 100),
    cue("Q", 103),
    ...followers.map((id, i) => cue(id, 101 + i, { trigger: withPrevious(0) })),
  ]);
  expect(followers.map((id) => frameOf(start, id))).toEqual([101, 102, 103, 104, 105]);
  expect(frameOf(start, "Q")).toBe(103);
  expect(order(start).filter((id) => id !== "Q")).toEqual(["P", ...followers]);
});

test("packed_followers_keep_their_order_through_a_frame_rate_change", () => {
  const followers = ["f1", "f2", "f3", "f4", "f5"];
  const start = settled([
    cue("P", 100),
    cue("Q", 103),
    ...followers.map((id, i) => cue(id, 101 + i, { trigger: withPrevious(0) })),
  ]);
  const timing = { frameRate: "24", offsetFrames: 0, preRollSeconds: 0 } as const;
  const retimed = resolveFollowers(start, setTrackTiming(start, "t1", timing));
  const frames = followers.map((id) => frameOf(retimed, id) as number);
  const anchor = frameOf(retimed, "P") as number;
  expect(frames[0]).toBe(anchor + 1);
  for (let i = 1; i < frames.length; i += 1) {
    expect(frames[i]).toBe((frames[i - 1] as number) + 1);
  }
  // Still the same chain: moving P takes all five along.
  const moved = resolveFollowers(retimed, moveCues(retimed, ["P"], 10, null));
  expect(followers.map((id) => frameOf(moved, id))).toEqual(frames.map((frame) => frame + 10));
});

test("moving_the_anchor_past_the_next_cue_takes_its_followers_along", () => {
  const followers = ["f1", "f2", "f3", "f4", "f5"];
  const start = settled([
    cue("P", 100),
    cue("Q", 103),
    ...followers.map((id, i) => cue(id, 101 + i, { trigger: withPrevious(0) })),
  ]);
  const moved = resolveFollowers(start, moveCues(start, ["P"], 10, null));
  expect(frameOf(moved, "P")).toBe(110);
  expect(frameOf(moved, "Q")).toBe(103);
  expect(followers.map((id) => frameOf(moved, id))).toEqual([111, 112, 113, 114, 115]);
  expect(order(moved)).toEqual(["Q", "P", ...followers]);
});

test("delay_zero_is_one_frame_after_the_anchor", () => {
  const start = settled([cue("A", 100), cue("B", 140, { trigger: withPrevious(0) })]);
  expect(frameOf(start, "B")).toBe(101);
});

test("deleting_the_anchor_keeps_the_follower_in_place_as_tc", () => {
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  const removed = resolveFollowers(start, removeCues(start, ["A"]));
  expect(at(removed, "B")).toMatchObject({ frame: 115, trigger: null });
});

test("deleting_the_anchor_of_a_chain_keeps_the_rest_following", () => {
  const start = settled([
    cue("A", 100),
    cue("B", 115, { trigger: withPrevious(0.5) }),
    cue("C", 130, { trigger: withPrevious(0.5) }),
  ]);
  const removed = resolveFollowers(start, removeCues(start, ["A"]));
  expect(at(removed, "B")).toMatchObject({ frame: 115, trigger: null });
  expect(at(removed, "C")).toMatchObject({ frame: 130, trigger: withPrevious(0.5) });
});

test("inserting_a_cue_between_makes_it_the_anchor", () => {
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  const added = addCues(start, [{ trackId: "t1", typeId: "light", frame: 110 }], () => "X").doc;
  const resolved = resolveFollowers(start, added);
  expect(frameOf(resolved, "B")).toBe(125);
  expect(at(resolved, "B")?.trigger).toEqual(withPrevious(0.5));
});

test("moving_only_the_follower_updates_its_delay", () => {
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  const moved = resolveFollowers(start, moveCues(start, ["B"], 15, null));
  expect(at(moved, "B")).toMatchObject({ frame: 130, trigger: withPrevious(1) });
  // The fade of the anchor is not part of the delay.
  const faded = settled([
    cue("A", 100, { fadeUp: 1 }),
    cue("B", 145, { trigger: afterPrevious(0.5) }),
  ]);
  const later = resolveFollowers(faded, moveCues(faded, ["B"], 15, null));
  expect(at(later, "B")).toMatchObject({ frame: 160, trigger: afterPrevious(1) });
});

test("moving_a_follower_before_its_anchor_makes_it_tc", () => {
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  const before = resolveFollowers(start, moveCues(start, ["B"], -20, null));
  expect(at(before, "B")).toMatchObject({ frame: 95, trigger: null });
  const onto = resolveFollowers(start, moveCues(start, ["B"], -15, null));
  expect(at(onto, "B")).toMatchObject({ frame: 100, trigger: null });
});

test("moving_anchor_and_follower_together_keeps_the_delay", () => {
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  const moved = resolveFollowers(start, moveCues(start, ["A", "B"], 30, null));
  expect(frameOf(moved, "A")).toBe(130);
  expect(at(moved, "B")).toMatchObject({ frame: 145, trigger: withPrevious(0.5) });
});

test("frame_rate_change_keeps_seconds", () => {
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  const timing = { frameRate: "24", offsetFrames: 0, preRollSeconds: 0 } as const;
  const retimed = resolveFollowers(start, setTrackTiming(start, "t1", timing));
  expect(frameOf(retimed, "A")).toBe(80);
  expect(frameOf(retimed, "B")).toBe(92);
});

test("a_first_cue_cannot_follow", () => {
  const start = settled([cue("A", 100), cue("B", 160)]);
  expect(setCueTrigger(start, ["A"], "withPrevious")).toBe(start);
  const other = settled([cue("A", 100), cue("S", 160, { typeId: "sound" })]);
  expect(setCueTrigger(other, ["S"], "withPrevious")).toBe(other);
});

test("switching_to_a_trigger_keeps_the_cue_in_place", () => {
  const start = settled([cue("A", 100, { fadeUp: 1 }), cue("B", 160)]);
  expect(followerGaps(start, ["B"], "withPrevious").get("B")).toBeCloseTo(2);
  expect(followerGaps(start, ["B"], "afterPrevious").get("B")).toBeCloseTo(1);
  const changed = setCueTrigger(start, ["B"], "afterPrevious");
  const resolved = resolveFollowers(start, changed);
  expect(at(resolved, "B")?.frame).toBe(160);
  expect(at(resolved, "B")?.trigger?.kind).toBe("afterPrevious");
  expect(at(resolved, "B")?.trigger?.delaySeconds).toBeCloseTo(1);
  // Back to TC keeps it in place too.
  const back = resolveFollowers(resolved, setCueTrigger(resolved, ["B"], null));
  expect(at(back, "B")).toMatchObject({ frame: 160, trigger: null });
});

test("a_gap_shorter_than_the_fade_is_zero", () => {
  const start = settled([cue("A", 100, { fadeDown: 5 }), cue("B", 160)]);
  expect(followerGaps(start, ["B"], "afterPrevious").get("B")).toBe(0);
  const resolved = resolveFollowers(start, setCueTrigger(start, ["B"], "afterPrevious"));
  expect(frameOf(resolved, "B")).toBe(250);
});

test("several_selected_cues_follow_one_another", () => {
  const start = settled([cue("A", 100), cue("B", 130), cue("C", 190)]);
  const changed = resolveFollowers(start, setCueTrigger(start, ["C", "B"], "withPrevious"));
  expect(at(changed, "B")).toMatchObject({ frame: 130, trigger: withPrevious(1) });
  expect(at(changed, "C")).toMatchObject({ frame: 190, trigger: withPrevious(2) });
  const moved = resolveFollowers(changed, moveCues(changed, ["A"], 6, null));
  expect([frameOf(moved, "B"), frameOf(moved, "C")]).toEqual([136, 196]);
});

test("a_delay_edit_moves_the_follower_and_skips_bad_values", () => {
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  const later = resolveFollowers(start, setCueTriggerDelay(start, ["B", "A"], 2));
  expect(at(later, "B")).toMatchObject({ frame: 160, trigger: withPrevious(2) });
  expect(at(later, "A")?.trigger).toBeNull();
  for (const bad of [-1, 3600.5, Number.NaN, Number.POSITIVE_INFINITY]) {
    expect(setCueTriggerDelay(start, ["B"], bad)).toBe(start);
  }
});

test("no_followers_returns_the_same_document", () => {
  const plain = settled([cue("A", 100), cue("B", 160)]);
  const moved = moveCues(plain, ["A"], 5, null);
  expect(resolveFollowers(plain, moved)).toBe(moved);
  const start = settled([cue("A", 100), cue("B", 115, { trigger: withPrevious(0.5) })]);
  const renamed = updateCue(start, "A", { label: "Go" });
  expect(resolveFollowers(start, renamed)).toBe(renamed);
  expect(resolveFollowers(start, start)).toBe(start);
});

function followerDocument(count: number): Cue[] {
  const cues: Cue[] = [];
  for (let i = 0; i < count; i += 1) {
    const follower = i % 10 === 9;
    cues.push(cue(`c${i}`, i * 10, follower ? { trigger: withPrevious(0.1) } : {}));
  }
  return cues;
}

test("large_document_is_fast", () => {
  const start = settled(followerDocument(100_000));
  const moved = moveCues(start, ["c50000"], 2, null);
  expect(frameOf(resolveFollowers(start, moved), "c50000")).toBe(500_002);
  // About 1 for linear work, about 10 for quadratic work; a fixed time limit would follow the
  // load of the machine instead.
  const grew = growth(
    (count) => {
      const small = settled(followerDocument(count));
      const smallMoved = moveCues(small, [`c${count / 2}`], 2, null);
      return () => void resolveFollowers(small, smallMoved);
    },
    10_000,
    100_000,
  );
  expect(grew).toBeLessThan(5);
});

function plainDocument(count: number) {
  const cues: Cue[] = [];
  for (let i = 0; i < count; i += 1) cues.push(cue(`c${i}`, i * 10));
  const start = settled(cues);
  const selected = cues.filter((_, i) => i % 10 === 5).map((one) => one.id);
  return { start, selected };
}

test("set_cue_trigger_on_a_large_selection_is_fast", () => {
  const { start, selected } = plainDocument(100_000);
  const changed = setCueTrigger(start, selected, "afterPrevious");
  expect(at(changed, "c95")?.trigger).toEqual(afterPrevious(1 / 3));
  expect(changed.cues.filter((one) => one.trigger !== null)).toHaveLength(10_000);
  // About 1 for linear work, about 10 for quadratic work.
  const grew = growth(
    (count) => {
      const small = plainDocument(count);
      return () => void setCueTrigger(small.start, small.selected, "afterPrevious");
    },
    10_000,
    100_000,
  );
  expect(grew).toBeLessThan(5);
});
