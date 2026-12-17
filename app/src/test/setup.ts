import { cleanup, configure } from "@testing-library/react";
import { afterEach } from "vitest";

// waitFor and findBy wait for work the app does (reading audio, saving); on a busy machine
// that takes longer than the 1 s default.
configure({ asyncUtilTimeout: 5000 });

afterEach(cleanup);

// jsdom has no canvas; the timeline paints nothing when there is no context.
HTMLCanvasElement.prototype.getContext = (() => null) as HTMLCanvasElement["getContext"];
