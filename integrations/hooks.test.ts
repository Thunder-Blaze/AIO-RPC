import { expect, test } from "bun:test";
import { agent } from "./lib.mjs";
test("hook only exports structured metadata", () => {
  const event = agent("t3", "planning", process.cwd(), "model-id");
  expect(event.phase).toBe("planning");
  expect(event.app).toBe("T3 Code");
  expect(JSON.stringify(event)).not.toContain(process.cwd());
  expect(agent("claude", "stop", process.cwd())).toEqual({
    source_id: "hook:claude",
    stop: true,
  });
});
