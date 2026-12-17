import { act, renderHook, waitFor } from "@testing-library/react";
import { createElement, type ReactNode } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { boot, ServicesProvider } from "../services";
import { songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import { clearVideoSources, replacingVideos, useVideoServing, useVideoSource } from "./sources";

function withVideo(doc: ProjectDocument, path: string): ProjectDocument {
  const [first, ...rest] = doc.tracks;
  if (!first) return doc;
  const media = {
    relativePath: null,
    absolutePath: path,
    offsetSeconds: 0,
    hidden: false,
    gainDb: 0,
    muted: false,
  };
  return { ...doc, tracks: [{ ...first, media: { ...first.media, aux1: media } }, ...rest] };
}

afterEach(() => clearVideoSources());

// The shell takes a serve only when its command runs, which may be after a later command.
async function slowShell() {
  const backend = new MemoryBackend();
  const serve = backend.serveVideo.bind(backend);
  const waiting: (() => void)[] = [];
  vi.spyOn(backend, "serveVideo").mockImplementation(
    (...args) =>
      new Promise((done, fail) => {
        waiting.push(() => serve(...args).then(done, fail));
      }),
  );
  const services = await boot(
    backend,
    "en",
    createMockTransport(() => 0),
  );
  const doc = withVideo(songProject(), "/v/a.mp4");
  const trackId = doc.tracks[0]?.id ?? "";
  act(() => {
    useDocument.getState().reset(doc, true);
    useSession.setState({ unverifiedPaths: [] });
  });
  const wrapper = ({ children }: { children: ReactNode }) =>
    createElement(ServicesProvider, { value: services }, children);
  const hook = renderHook(
    () => {
      useVideoServing();
      return useVideoSource(trackId, "aux1");
    },
    { wrapper },
  );
  const release = async () => {
    for (const next of waiting.splice(0)) next();
    await act(() => new Promise((done) => setTimeout(done, 0)));
  };
  const repick = (path: string) =>
    act(() => useDocument.getState().reset(withVideo(useDocument.getState().document, path), true));
  return { backend, trackId, hook, release, repick };
}

test("a serve asked for before the table is cleared lands before the clear", async () => {
  const { backend, trackId, release } = await slowShell();
  await waitFor(() => expect(backend.serveVideo).toHaveBeenCalledTimes(1));
  const clear = vi.spyOn(backend, "clearVideos");
  const cleared = replacingVideos(() => backend.clearVideos());
  await act(() => new Promise((done) => setTimeout(done, 0)));
  expect(clear).not.toHaveBeenCalled();
  await release();
  await cleared;
  expect(clear).toHaveBeenCalled();
  expect(backend.servedVideo(trackId, "aux1")).toBeNull();
});

test("a serve asked for while a project opens never reaches the shell", async () => {
  const { backend, release, repick } = await slowShell();
  await release();
  let finish = () => {};
  const gate = new Promise<void>((done) => {
    finish = done;
  });
  const opening = replacingVideos(() => gate);
  repick("/v/b.mp4");
  finish();
  await opening;
  await release();
  expect(backend.serveVideo).not.toHaveBeenCalledWith(expect.anything(), "aux1", "/v/b.mp4");
});

test("an open that fails lets the serves asked for meanwhile go on", async () => {
  const { hook, release, repick } = await slowShell();
  await release();
  const opening = replacingVideos(async () => {
    throw new Error("no project");
  });
  repick("/v/b.mp4");
  await expect(opening).rejects.toThrow("no project");
  await act(() => new Promise((done) => setTimeout(done, 0)));
  await release();
  expect(hook.result.current).toMatchObject({ path: "/v/b.mp4", status: "ready" });
});
