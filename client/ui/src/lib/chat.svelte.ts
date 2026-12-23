// The state of the client, and everything that changes it.

import { SvelteMap } from "svelte/reactivity";
import * as api from "./api";
import { ApiError, type Config } from "./api";
import { t } from "./i18n.svelte";
import {
  authorOf,
  domainOf,
  INVITE,
  isRoom,
  localPart,
  MESSAGE,
  newId,
  NOTICE,
  peerOf,
  text,
  type Contact,
  type Conversation,
  type Data,
  type Failure,
  type FileInfo,
  type Member,
  type Presence,
  type Profile,
  type Room,
  type Show,
  type Stanza,
} from "./protocol";
import { apply, change, fail, insert, isVisible, prepend, type Item } from "./timeline";

interface Timeline {
  items: Item[];
  /** There is something older on the server. */
  more: boolean;
  loading: boolean;
}

interface Typing {
  who: string;
  name: string;
  timer: ReturnType<typeof setTimeout>;
}

const PAGE = 50;
const TYPING_MS = 10_000;
const RETRIES = 6;

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

class Chat {
  phase = $state<"loading" | "login" | "ready">("loading");
  config = $state.raw<Config | null>(null);
  me = $state("");
  connected = $state(false);
  /** The address of the open conversation. */
  current = $state<string | null>(null);
  conversations = $state.raw<Conversation[]>([]);
  contacts = $state.raw<Contact[]>([]);
  members = $state.raw<Member[]>([]);
  toast = $state<string | null>(null);
  /** How many messages were unread when the conversation was opened. */
  unreadAtOpen = $state(0);
  status = $state<{ show: Show; text: string }>({ show: "online", text: "" });

  presences = new SvelteMap<string, Presence>();
  profiles = new SvelteMap<string, Profile>();
  rooms = new SvelteMap<string, Room>();
  timelines = new SvelteMap<string, Timeline>();
  typing = new SvelteMap<string, Typing[]>();

  unread = $derived(this.conversations.reduce((sum, item) => sum + item.unread, 0));

  #stream: EventSource | null = null;
  #position: number | null = null;
  #requested = new Set<string>();
  #toastTimer: ReturnType<typeof setTimeout> | undefined;
  #typedAt = 0;

  // ---- Coming and going -------------------------------------------------------------------------

  async start() {
    window.addEventListener("focus", () => this.#attend());
    document.addEventListener("visibilitychange", () => this.#attend());
    window.addEventListener("hashchange", () => this.#followHash());
    for (;;) {
      try {
        this.config ??= await api.getConfig();
        await this.#signIn();
        return;
      } catch (error) {
        if (error instanceof ApiError && error.code === 401) {
          this.phase = "login";
          return;
        }
        this.say(t("offline"));
        await pause(3000);
      }
    }
  }

  async enter(how: "login" | "register", user: string, password: string) {
    await api.enter(how, user.trim(), password);
    await this.#signIn();
  }

  async #signIn() {
    const answer = await api.send({
      id: newId(),
      type: "iq",
      struct: "jmpp:profile",
      data: { type: "get" },
    });
    this.me = answer.target ?? "";
    this.profiles.set(this.me, answer.data.this as Profile);
    this.#connect();
    await this.#reload();
    this.phase = "ready";
    this.#followHash();
  }

  async logout() {
    await api.logout();
    location.replace("/"); // the simplest way to forget everything
  }

  #connect() {
    this.#stream?.close();
    const from = this.#position === null ? "" : `?after=${this.#position}`;
    const stream = new EventSource(`/api/stream${from}`);
    this.#stream = stream;
    stream.addEventListener("stanza", (event) => {
      const stanza = JSON.parse((event as MessageEvent<string>).data) as Stanza;
      if (stanza.seq !== undefined) this.#position = stanza.seq;
      this.#receive(stanza);
    });
    stream.onerror = async () => {
      this.connected = false;
      // Lost connections heal by themselves; refused ones do not.
      if (stream.readyState !== EventSource.CLOSED) return;
      await pause(3000);
      try {
        await api.iq("get", "jmpp:ping");
      } catch (error) {
        if (error instanceof ApiError && error.code === 401) {
          location.replace("/");
          return;
        }
      }
      if (this.#stream === stream) this.#connect();
    };
  }

  async #reload() {
    const [conversations, contacts] = await Promise.all([
      api.iq<Conversation[]>("get", "jmpp:inbox"),
      api.iq<Contact[]>("get", "jmpp:roster"),
    ]);
    this.conversations = conversations;
    this.contacts = contacts;
    for (const { contact } of contacts) this.#learn(contact);
    for (const item of conversations) this.#learn(item.with);
  }

  // ---- What arrives -----------------------------------------------------------------------------

  #receive(stanza: Stanza) {
    switch (stanza.type) {
      case "service":
        this.connected = true;
        if (!stanza.data.resumed && this.phase === "ready") {
          // Too much has happened, so the caches are worth nothing.
          this.timelines.clear();
          void this.#reload().then(() => {
            if (this.current) void this.#load(this.current);
          });
        }
        if (this.status.show !== "online" || this.status.text) void this.#announce();
        return;
      case "presence":
        this.#see(stanza);
        return;
      case "error":
        this.#refused(peerOf(stanza, this.me), stanza.id, stanza.data as unknown as Failure);
        return;
    }
    switch (stanza.struct) {
      case "jmpp:notify:roster":
        void this.#reloadContacts();
        return;
      case "jmpp:notify:profile":
        this.profiles.set(stanza.source ?? "", stanza.data.this as Profile);
        return;
      case "jmpp:message#typing":
        this.#hearTyping(stanza);
        return;
      case "jmpp:message#read":
        this.#hearRead(stanza);
        return;
    }
    if (isVisible(stanza)) this.#show(stanza);
    else this.#operate(stanza);
  }

  #see(stanza: Stanza) {
    const offline = stanza.data.type === "unavailable";
    this.presences.set(stanza.source ?? "", {
      show: offline ? "offline" : ((text(stanza, "show") || "online") as Show),
      text: text(stanza, "this"),
      last: text(stanza, "last"),
    });
  }

  #show(stanza: Stanza) {
    const peer = peerOf(stanza, this.me);
    const mine = authorOf(stanza) === this.me;
    if (stanza.struct === NOTICE) this.#noticed(peer, stanza);
    const timeline = this.timelines.get(peer);
    if (timeline) this.timelines.set(peer, { ...timeline, items: insert(timeline.items, stanza) });
    if (stanza.struct === MESSAGE) this.#stopTyping(peer, authorOf(stanza));

    const known = this.conversations.find((item) => item.with === peer);
    if (known?.last?.id === stanza.id) return this.#patch(peer, { last: stanza });
    const counts = !mine && stanza.struct !== NOTICE;
    if (known) {
      this.#patch(peer, { last: stanza, unread: mine ? 0 : known.unread + (counts ? 1 : 0) }, true);
    } else if (
      stanza.struct !== NOTICE ||
      stanza.data.who !== this.me ||
      stanza.data.type !== "left"
    ) {
      const joined = stanza.struct !== INVITE;
      const fresh = { with: peer, unread: counts ? 1 : 0, last: stanza, read: null, joined };
      this.conversations = [fresh, ...this.conversations];
      this.#learn(peer);
    }
    if (counts) this.#notify(peer, stanza);
    if (peer === this.current) this.#attend();
  }

  #noticed(room: string, stanza: Stanza) {
    const about = stanza.data.who === this.me;
    const what = text(stanza, "type");
    if ((about && (what === "kicked" || what === "banned")) || what === "destroyed") {
      this.#patch(room, { joined: false });
    } else if (about && what === "left") {
      this.conversations = this.conversations.filter((item) => item.with !== room);
      if (this.current === room) this.open(null);
      return;
    } else if (about && (what === "joined" || what === "created")) {
      this.#patch(room, { joined: true });
    }
    if (what === "config") {
      const known = this.rooms.get(room);
      this.rooms.set(room, { ...known, ...(stanza.data.this as Room) });
    } else if (what === "role" && about) {
      void this.refreshRoom(room);
    }
    if (room === this.current) void this.loadMembers();
  }

  #operate(operation: Stanza) {
    const peer = peerOf(operation, this.me);
    const timeline = this.timelines.get(peer);
    if (timeline)
      this.timelines.set(peer, { ...timeline, items: apply(timeline.items, operation) });
    const last = this.conversations.find((item) => item.with === peer)?.last;
    if (last && last.id === operation.data.ref)
      this.#patch(peer, { last: change(last, operation) });
  }

  #hearRead(stanza: Stanza) {
    const peer = peerOf(stanza, this.me);
    const ref = text(stanza, "ref");
    if (stanza.source !== this.me) return this.#patch(peer, { peer_read: ref });
    const items = this.timelines.get(peer)?.items ?? [];
    const at = items.findLastIndex((item) => item.id === ref);
    const rest = at < 0 ? 0 : items.slice(at + 1).filter((item) => this.#counts(item)).length;
    this.#patch(peer, { read: ref, unread: rest });
  }

  #counts(item: Item) {
    return item.struct !== NOTICE && authorOf(item) !== this.me;
  }

  #hearTyping(stanza: Stanza) {
    const peer = peerOf(stanza, this.me);
    const who = authorOf(stanza);
    if (who === this.me) return;
    this.#stopTyping(peer, who);
    if (stanza.data.this !== "composing") return;
    const timer = setTimeout(() => this.#stopTyping(peer, who), TYPING_MS);
    const name = text(stanza, "nick") || this.name(who);
    this.typing.set(peer, [...(this.typing.get(peer) ?? []), { who, name, timer }]);
  }

  #stopTyping(peer: string, who: string) {
    const typing = this.typing.get(peer);
    const gone = typing?.find((item) => item.who === who);
    if (!typing || !gone) return;
    clearTimeout(gone.timer);
    this.typing.set(
      peer,
      typing.filter((item) => item !== gone),
    );
  }

  #refused(peer: string, id: string, failure: Failure) {
    const timeline = this.timelines.get(peer);
    if (timeline?.items.some((item) => item.id === id)) {
      this.timelines.set(peer, { ...timeline, items: fail(timeline.items, id, failure) });
    } else {
      this.say(failure.text);
    }
  }

  #patch(address: string, changes: Partial<Conversation>, toTop = false) {
    const old = this.conversations.find((item) => item.with === address);
    if (!old) return;
    const item = { ...old, ...changes };
    this.conversations = toTop
      ? [item, ...this.conversations.filter((other) => other !== old)]
      : this.conversations.map((other) => (other === old ? item : other));
  }

  #notify(peer: string, stanza: Stanza) {
    if (this.#attentive() && peer === this.current) return;
    if (!("Notification" in window) || Notification.permission !== "granted") return;
    if (localStorage.getItem("notifications") !== "on") return;
    const body = this.preview(stanza);
    // Rooms are noisy: only being called by name is worth an interruption.
    const names = [this.name(this.me), localPart(this.me)].map((name) => name.toLowerCase());
    const called = names.some((name) => body.toLowerCase().includes(name));
    if (isRoom(peer) && stanza.struct === MESSAGE && !called) return;
    const notification = new Notification(this.name(peer), { body, tag: peer, icon: "/lamp.svg" });
    notification.onclick = () => {
      window.focus();
      this.open(peer);
      notification.close();
    };
  }

  // ---- Conversations ----------------------------------------------------------------------------

  open(address: string | null) {
    const hash = address ? `#${encodeURIComponent(address)}` : "";
    if (location.hash !== hash) history.pushState(null, "", hash || location.pathname);
    this.#enter(address);
  }

  #followHash() {
    if (this.phase === "ready") this.#enter(decodeURIComponent(location.hash.slice(1)) || null);
  }

  #enter(address: string | null) {
    if (address === this.current) return;
    this.current = address;
    this.members = [];
    if (!address) return;
    this.unreadAtOpen = this.conversation?.unread ?? 0;
    this.#learn(address);
    if (this.timelines.has(address)) this.#attend();
    else void this.#load(address);
    if (isRoom(address)) {
      void this.refreshRoom(address);
      void this.loadMembers();
    }
  }

  get conversation(): Conversation | undefined {
    return this.conversations.find((item) => item.with === this.current);
  }

  async #load(address: string) {
    this.timelines.set(address, { items: [], more: false, loading: true });
    await this.loadMore(address);
    if (address === this.current) this.#attend();
  }

  async loadMore(address: string) {
    const before = this.timelines.get(address)?.items.find((item) => !item.pending)?.id;
    const timeline = this.timelines.get(address);
    if (timeline) this.timelines.set(address, { ...timeline, loading: true });
    const joined = this.conversations.find((item) => item.with === address)?.joined;
    // A room keeps its own history. What we have got ourselves stays with us after leaving.
    const [target, data] =
      isRoom(address) && joined ? [address, {}] : [undefined, { with: address }];
    let page = { stanzas: [] as Stanza[], more: false };
    try {
      page = await api.iq("get", "jmpp:archive", target, { ...data, before, limit: PAGE });
    } catch (error) {
      this.complain(error);
    }
    const items = this.timelines.get(address)?.items ?? [];
    this.timelines.set(address, {
      items: prepend(items, page.stanzas),
      more: page.more,
      loading: false,
    });
  }

  #attentive() {
    return document.visibilityState === "visible" && document.hasFocus();
  }

  /** Marks what is on the screen as read, if somebody is looking. */
  #attend() {
    const conversation = this.conversation;
    if (!conversation || conversation.unread === 0 || !this.#attentive()) return;
    const items = this.timelines.get(conversation.with)?.items ?? [];
    const ref = items.findLast((item) => !item.pending)?.id;
    if (!ref) return;
    this.#patch(conversation.with, { unread: 0, read: ref });
    void this.#operation(conversation.with, "read", { ref }).catch(() => {});
  }

  // ---- What we do -------------------------------------------------------------------------------

  async post(address: string, body: string, files: FileInfo[] = [], reply?: string) {
    const data: Data = { type: isRoom(address) ? "groupchat" : "chat" };
    if (body) data.this = body;
    if (files.length > 0) data.files = files;
    if (reply) data.reply = reply;
    const stanza: Stanza = { id: newId(), type: "message", struct: MESSAGE, target: address, data };
    await this.#deliver(address, stanza);
  }

  /** Tries a failed message again. It keeps its id, so it cannot arrive twice. */
  async repost(address: string, item: Item) {
    const { id, type, struct, data } = item;
    const { author: _author, nick: _nick, ...rest } = data;
    await this.#deliver(address, { id, type, struct, target: address, data: rest });
  }

  async #deliver(address: string, stanza: Stanza) {
    const timeline = this.timelines.get(address) ?? { items: [], more: false, loading: false };
    const room = isRoom(address);
    const shown: Item = {
      ...stanza,
      source: room ? address : this.me,
      time: new Date().toISOString(),
      data: room ? { ...stanza.data, author: this.me, nick: this.name(this.me) } : stanza.data,
      pending: true,
    };
    this.timelines.set(address, { ...timeline, items: insert(timeline.items, shown) });
    for (let attempt = 0; ; attempt++) {
      try {
        const ack = await api.send(stanza);
        this.#acknowledge(address, stanza.id, ack);
        return;
      } catch (error) {
        const refusal =
          error instanceof ApiError ? error : new ApiError(0, "unknown", String(error));
        if (!refusal.transient || attempt >= RETRIES) {
          const { code, reason, text } = refusal;
          this.#refused(address, stanza.id, { code, reason, text });
          return;
        }
        await pause(1000 * 2 ** attempt);
      }
    }
  }

  #acknowledge(address: string, id: string, ack: Stanza) {
    const timeline = this.timelines.get(address);
    const item = timeline?.items.find((item) => item.id === id);
    // The stream may have been faster.
    if (!timeline || !item?.pending) return;
    const { pending: _, ...sent } = item;
    this.timelines.set(address, {
      ...timeline,
      items: insert(timeline.items, { ...sent, time: ack.time ?? item.time }),
    });
  }

  async #operation(target: string, name: string, data: Data) {
    const struct = `jmpp:message#${name}`;
    await api.send({ id: newId(), type: "message", struct, target, data });
  }

  edit = (item: Item, body: string) =>
    this.attempt(this.#operation(this.#where(item), "edit", { ref: item.id, this: body }));

  retract = (item: Item) =>
    this.attempt(this.#operation(this.#where(item), "retract", { ref: item.id }));

  react(item: Item, reaction: string) {
    const mine = Object.entries(item.state?.reactions ?? {})
      .filter(([, authors]) => authors.includes(this.me))
      .map(([reaction]) => reaction);
    const chosen = mine.includes(reaction)
      ? mine.filter((other) => other !== reaction)
      : [...mine, reaction].slice(-5);
    return this.attempt(
      this.#operation(this.#where(item), "react", { ref: item.id, this: chosen }),
    );
  }

  #where(item: Item): string {
    return peerOf(item, this.me);
  }

  typed(address: string) {
    if (Date.now() - this.#typedAt < TYPING_MS / 2) return;
    this.#typedAt = Date.now();
    void this.#operation(address, "typing", { this: "composing" }).catch(() => {});
  }

  stoppedTyping() {
    this.#typedAt = 0;
  }

  async hide(address: string) {
    await api.iq("set", "jmpp:inbox#close", undefined, { with: address });
    this.conversations = this.conversations.filter((item) => item.with !== address);
    if (this.current === address) this.open(null);
  }

  setStatus(show: Show, text: string) {
    this.status = { show, text };
    return this.attempt(this.#announce());
  }

  #announce() {
    const { show, text } = this.status;
    const data = { type: "available", show, this: text };
    return api.send({ id: newId(), type: "presence", struct: "jmpp:presence", data });
  }

  // ---- People and rooms -------------------------------------------------------------------------

  contact(address: string): Contact | undefined {
    return this.contacts.find((item) => item.contact === address);
  }

  name(address: string): string {
    if (isRoom(address)) return this.rooms.get(address)?.name || localPart(address);
    return this.contact(address)?.name || this.profiles.get(address)?.name || localPart(address);
  }

  /** One line that stands for a stanza in lists and notifications. */
  preview(stanza: Stanza): string {
    if (stanza.struct === INVITE) {
      const room = text(stanza, "name");
      return t("invitesYou", { name: text(stanza, "nick"), room });
    }
    if (stanza.struct === NOTICE) return this.describe(stanza);
    if (stanza.state?.retracted) return t("retracted");
    const files = Array.isArray(stanza.data.files) ? (stanza.data.files as FileInfo[]) : [];
    const body = text(stanza, "this") || files.map((file) => `📎 ${file.name}`).join(", ");
    const who = isRoom(stanza.source ?? "") ? `${text(stanza, "nick")}: ` : "";
    return who + body.replace(/^\/me /, "");
  }

  describe(notice: Stanza): string {
    const who = text(notice, "nick") || localPart(text(notice, "who"));
    const by = this.name(text(notice, "by"));
    const role = text(notice, "role");
    switch (notice.data.type) {
      case "created":
        return t("evCreated", { who });
      case "joined":
        return t("evJoined", { who });
      case "left":
        return t("evLeft", { who });
      case "kicked":
        return t("evKicked", { who, by });
      case "banned":
        return t("evBanned", { who, by });
      case "unbanned":
        return t("evUnbanned", { who, by });
      case "role":
        return t("evRole", { who, by, role: isRole(role) ? t(role) : role });
      case "config":
        return t("evConfig", { by });
      case "destroyed":
        return t("evDestroyed", { by });
      default:
        return text(notice, "type");
    }
  }

  /** The URL of a picture if it may be shown without telling a stranger's server about us. */
  avatar(address: string): string | null {
    const url = this.profiles.get(address)?.avatar;
    if (!url) return null;
    const local = this.localFile(url);
    return local ?? (this.contact(address)?.state === "mutual" ? url : null);
  }

  /** The address of a file on our own site, or null if it is on another server. */
  localFile(url: string): string | null {
    const prefix = `${this.config?.api}/files/`;
    return url.startsWith(prefix) ? `/files/${url.slice(prefix.length)}` : null;
  }

  /** Fetches the profile or the description behind an address once. */
  #learn(address: string) {
    if (this.#requested.has(address)) return;
    this.#requested.add(address);
    if (isRoom(address)) {
      void this.refreshRoom(address);
      return;
    }
    api.iq<Profile>("get", "jmpp:profile", address).then(
      (profile) => this.profiles.set(address, profile),
      (error) => {
        if (error instanceof ApiError && error.transient) this.#requested.delete(address);
      },
    );
  }

  async refreshRoom(address: string) {
    try {
      this.rooms.set(address, await api.iq<Room>("get", "jmpp:info", address));
    } catch {
      // A private room that we are not in. An invitation tells at least the name.
      const last = this.conversations.find((item) => item.with === address)?.last;
      if (last?.struct !== INVITE || this.rooms.has(address)) return;
      const [name, topic] = [text(last, "name"), text(last, "topic")];
      this.rooms.set(address, {
        address,
        name,
        topic,
        access: "invite",
        listed: false,
        members: 0,
      });
    }
  }

  async loadMembers() {
    const room = this.current;
    if (!room || !isRoom(room) || !this.conversation?.joined) return;
    try {
      const members = await api.iq<Member[]>("get", "jmpp:room#members", room);
      if (this.current !== room) return;
      this.members = members;
      for (const member of members) if (this.#near(member.address)) this.#learn(member.address);
    } catch (error) {
      this.complain(error);
    }
  }

  #near(address: string) {
    return domainOf(address) === this.config?.domain;
  }

  async #reloadContacts() {
    this.contacts = await api.iq<Contact[]>("get", "jmpp:roster");
    for (const { contact } of this.contacts) this.#learn(contact);
  }

  async subscribe(address: string, type: "subscribe" | "subscribed" | "unsubscribed", note = "") {
    const data: Data = note ? { type, this: note } : { type };
    await api.send({
      id: newId(),
      type: "presence",
      struct: "jmpp:presence",
      target: address,
      data,
    });
  }

  async join(address: string) {
    const room = await api.iq<Room>("set", "jmpp:room#join", address);
    this.#joined(address, room);
  }

  async createRoom(address: string, config: Data) {
    const room = await api.iq<Room>("set", "jmpp:room#create", address, config);
    this.#joined(address, room);
  }

  #joined(address: string, room: Room) {
    this.rooms.set(address, room);
    this.#requested.add(address);
    if (this.conversations.some((item) => item.with === address)) {
      this.#patch(address, { joined: true });
    } else {
      const fresh = { with: address, unread: 0, last: null, read: null, joined: true };
      this.conversations = [fresh, ...this.conversations];
    }
    // From now on the history comes from the room.
    this.timelines.delete(address);
    if (this.current === address) {
      void this.#load(address);
      void this.loadMembers();
    } else {
      this.open(address);
    }
  }

  roomRequest(name: string, data: Data = {}) {
    return api.iq("set", `jmpp:room#${name}`, this.current ?? undefined, data);
  }

  /** Completes `bob` to `bob@example.org`. */
  complete(raw: string): string {
    const address = raw.trim().toLowerCase();
    return address.includes("@") ? address : `${address}@${this.config?.domain}`;
  }

  // ---- Errors -----------------------------------------------------------------------------------

  say(message: string) {
    clearTimeout(this.#toastTimer);
    this.toast = message;
    this.#toastTimer = setTimeout(() => (this.toast = null), 6000);
  }

  complain(error: unknown) {
    this.say(error instanceof ApiError ? error.text : String(error));
  }

  /** Waits for something and shows what went wrong. Returns whether it worked. */
  async attempt(work: Promise<unknown>): Promise<boolean> {
    try {
      await work;
      return true;
    } catch (error) {
      this.complain(error);
      return false;
    }
  }
}

function isRole(raw: string): raw is "owner" | "admin" | "member" | "visitor" | "banned" {
  return ["owner", "admin", "member", "visitor", "banned"].includes(raw);
}

export const chat = new Chat();
