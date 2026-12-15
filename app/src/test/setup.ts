import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

afterEach(cleanup);

// jsdom has no canvas; the timeline paints nothing when there is no context.
HTMLCanvasElement.prototype.getContext = (() => null) as HTMLCanvasElement["getContext"];
