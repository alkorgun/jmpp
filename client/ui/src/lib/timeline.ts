// What stanzas do to a list of messages. The server does the same to its log, so applying an
// operation whose effect is already there changes nothing.

import { authorOf, INVITE, MESSAGE, NOTICE, text, type Stanza } from "./protocol";

/** A stanza on the screen. Those of our own are shown before the server has them. */
export interface Item extends Stanza {
  pending?: boolean;
}

export function isVisible(stanza: Stanza): boolean {
  return stanza.struct === MESSAGE || stanza.struct === NOTICE || stanza.struct === INVITE;
}

/** Adds a stanza at the end, or replaces the one with the same id where it is. */
export function insert(items: Item[], stanza: Item): Item[] {
  const at = items.findLastIndex((item) => item.id === stanza.id);
  return at < 0 ? [...items, stanza] : items.with(at, stanza);
}

/** Puts an older page in front. */
export function prepend(items: Item[], page: Stanza[]): Item[] {
  const known = new Set(items.map((item) => item.id));
  return [...page.filter((stanza) => !known.has(stanza.id)), ...items];
}

/** Applies an edit, a reaction or a retraction. Returns the same list if it concerns none of it. */
export function apply(items: Item[], operation: Stanza): Item[] {
  const at = items.findLastIndex((item) => item.id === text(operation, "ref"));
  const item = items[at];
  if (!item) return items;
  const changed = change(item, operation);
  return changed === item ? items : items.with(at, changed);
}

export function change(item: Item, operation: Stanza): Item {
  if (item.state?.retracted) return item;
  const { failed: _, ...state } = item.state ?? {};
  switch (operation.struct) {
    case "jmpp:message#edit": {
      const data = { ...item.data, this: operation.data.this };
      return { ...item, data, state: { ...state, edited: operation.time ?? "" } };
    }
    case "jmpp:message#retract": {
      const { type, author, nick } = item.data;
      return { ...item, data: { type, author, nick }, state: { retracted: operation.time ?? "" } };
    }
    case "jmpp:message#react": {
      const chosen = Array.isArray(operation.data.this) ? (operation.data.this as string[]) : [];
      const reactions = react(state.reactions ?? {}, authorOf(operation), chosen);
      return { ...item, state: { ...state, reactions } };
    }
    default:
      return item;
  }
}

function react(before: Record<string, string[]>, who: string, chosen: string[]) {
  const after: Record<string, string[]> = {};
  for (const [reaction, authors] of Object.entries(before)) {
    const others = authors.filter((author) => author !== who);
    const now = chosen.includes(reaction) ? [...others, who] : others;
    if (now.length > 0) after[reaction] = now;
  }
  for (const reaction of chosen) after[reaction] ??= [who];
  return after;
}

/** Marks a message that could not be delivered. */
export function fail(
  items: Item[],
  id: string,
  failed: NonNullable<Stanza["state"]>["failed"],
): Item[] {
  const at = items.findLastIndex((item) => item.id === id);
  const item = items[at];
  if (!item) return items;
  return items.with(at, { ...item, pending: false, state: { ...item.state, failed } });
}

const GROUP_MS = 5 * 60 * 1000;

/** Whether a message continues the one above it, by the same person and shortly after. */
export function continues(previous: Item | undefined, item: Item): boolean {
  return (
    !!previous &&
    previous.struct === MESSAGE &&
    item.struct === MESSAGE &&
    authorOf(previous) === authorOf(item) &&
    !text(item, "reply") &&
    Date.parse(item.time ?? "") - Date.parse(previous.time ?? "") < GROUP_MS &&
    sameDay(previous.time, item.time)
  );
}

export function sameDay(a: string | undefined, b: string | undefined): boolean {
  return new Date(a ?? "").toDateString() === new Date(b ?? "").toDateString();
}
