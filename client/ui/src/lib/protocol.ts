// The parts of the protocol that the client deals with. See the `spec` directory.

export type Data = Record<string, unknown>;

export interface Stanza {
  id: string;
  type: string;
  struct: string;
  source?: string;
  target?: string;
  time?: string;
  seq?: number;
  data: Data;
  state?: State;
}

export interface State {
  edited?: string;
  retracted?: string;
  reactions?: Record<string, string[]>;
  failed?: Failure;
}

export interface Failure {
  code: number;
  reason: string;
  text: string;
}

export interface FileInfo {
  url: string;
  name: string;
  mime: string;
  size: number;
  width?: number;
  height?: number;
}

export interface Conversation {
  with: string;
  unread: number;
  last: Stanza | null;
  read: string | null;
  peer_read?: string | null;
  joined?: boolean;
}

export interface Contact {
  contact: string;
  state: "outgoing" | "incoming" | "mutual";
  name: string | null;
  note: string | null;
}

export interface Profile {
  name: string | null;
  bio: string | null;
  avatar: string | null;
}

export type Role = "owner" | "admin" | "member" | "visitor" | "banned";

export interface Room {
  address: string;
  name: string;
  topic: string;
  access: "open" | "invite";
  listed: boolean;
  members: number;
  role?: Role | null;
}

export interface Member {
  address: string;
  nick: string;
  role: Role;
}

export interface Session {
  id: string;
  resource: string;
  created: string;
  last_seen: string;
  current: boolean;
}

export type Show = "online" | "chat" | "away" | "xa" | "dnd" | "offline";

export interface Presence {
  show: Show;
  text: string;
  last?: string;
}

export const MESSAGE = "jmpp:message";
export const NOTICE = "jmpp:notify:room";
export const INVITE = "jmpp:notify:invite";

const RANK: Record<Role, number> = { banned: 0, visitor: 1, member: 2, admin: 3, owner: 4 };

/** Whether somebody with the role `mine` may manage somebody with the role `theirs`. */
export function outranks(mine: Role | null | undefined, theirs: Role): boolean {
  if (!mine || RANK[mine] < RANK.admin) return false;
  return mine === "owner" || RANK[mine] > RANK[theirs];
}

export function atLeast(mine: Role | null | undefined, role: Role): boolean {
  return !!mine && RANK[mine] >= RANK[role];
}

export function isRoom(address: string): boolean {
  return address.startsWith("#");
}

export function localPart(address: string): string {
  return address.replace(/^#/, "").replace(/@.*$/, "");
}

export function domainOf(address: string): string {
  return address.slice(address.indexOf("@") + 1);
}

/** Who wrote it: rooms speak for their members and name them. */
export function authorOf(stanza: Stanza): string {
  const source = stanza.source ?? "";
  return isRoom(source) ? text(stanza, "author") : source;
}

/** The other side of the conversation that a stanza belongs to. */
export function peerOf(stanza: Stanza, me: string): string {
  return (stanza.source === me ? stanza.target : stanza.source) ?? me;
}

export function text(stanza: Stanza, key: string): string {
  const value = stanza.data[key];
  return typeof value === "string" ? value : "";
}

export function filesOf(stanza: Stanza): FileInfo[] {
  return Array.isArray(stanza.data.files) ? (stanza.data.files as FileInfo[]) : [];
}

/** A random identifier. `crypto.randomUUID` is missing on pages without HTTPS. */
export function newId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}
