import { describe, expect, it } from "vitest";
import type { Stanza } from "./protocol";
import { apply, continues, fail, insert, prepend } from "./timeline";

const message = (id: string, extra: Partial<Stanza> = {}): Stanza => ({
  id,
  type: "message",
  struct: "jmpp:message",
  source: "alice@a.test",
  target: "bob@a.test",
  time: "2026-12-23T12:00:00.000Z",
  data: { type: "chat", this: id },
  ...extra,
});

const operation = (name: string, ref: string, value?: unknown, source = "alice@a.test"): Stanza =>
  message("op", { struct: `jmpp:message#${name}`, source, data: { ref, this: value } });

describe("insert", () => {
  it("replaces a pending message in place", () => {
    const items = [{ ...message("1"), pending: true }, message("2")];
    const after = insert(items, message("1", { seq: 7 }));
    expect(after.map((item) => [item.id, item.seq, "pending" in item])).toEqual([
      ["1", 7, false],
      ["2", undefined, false],
    ]);
  });
});

describe("prepend", () => {
  it("skips what is known", () => {
    const after = prepend([message("2"), message("3")], [message("1"), message("2")]);
    expect(after.map((item) => item.id)).toEqual(["1", "2", "3"]);
  });
});

describe("apply", () => {
  it("edits", () => {
    const [item] = apply([message("1")], operation("edit", "1", "new"));
    expect(item?.data.this).toBe("new");
    expect(item?.state?.edited).toBeTruthy();
  });

  it("replaces the reactions of one person only, and is idempotent", () => {
    let items = [message("1", { state: { reactions: { "👍": ["alice@a.test", "bob@a.test"] } } })];
    for (let round = 0; round < 2; round++) {
      items = apply(items, operation("react", "1", ["🔥"], "bob@a.test"));
      expect(items[0]?.state?.reactions).toEqual({ "👍": ["alice@a.test"], "🔥": ["bob@a.test"] });
    }
    items = apply(items, operation("react", "1", [], "bob@a.test"));
    expect(items[0]?.state?.reactions).toEqual({ "👍": ["alice@a.test"] });
  });

  it("leaves nothing of a retracted message", () => {
    let items = apply([message("1")], operation("retract", "1"));
    expect(items[0]?.data.this).toBeUndefined();
    items = apply(items, operation("edit", "1", "back again"));
    expect(items[0]?.data.this).toBeUndefined();
  });

  it("ignores what it does not know", () => {
    const items = [message("1")];
    expect(apply(items, operation("edit", "9", "x"))).toBe(items);
  });
});

it("marks failures", () => {
  const failed = { code: 404, reason: "not-found", text: "nobody" };
  expect(fail([message("1")], "1", failed)[0]?.state?.failed).toEqual(failed);
});

it("groups messages of one author", () => {
  const later = (minutes: number) => new Date(Date.UTC(2026, 11, 23, 12, minutes)).toISOString();
  expect(continues(message("1"), message("2", { time: later(4) }))).toBe(true);
  expect(continues(message("1"), message("2", { time: later(6) }))).toBe(false);
  expect(continues(message("1"), message("2", { source: "bob@a.test" }))).toBe(false);
  expect(continues(undefined, message("1"))).toBe(false);
});
