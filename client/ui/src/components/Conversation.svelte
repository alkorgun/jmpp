<script lang="ts">
  import { tick } from "svelte";
  import { chat } from "../lib/chat.svelte";
  import { day, moment, t, type Key } from "../lib/i18n.svelte";
  import { authorOf, INVITE, isRoom, MESSAGE, NOTICE, text } from "../lib/protocol";
  import { continues, sameDay, type Item } from "../lib/timeline";
  import Avatar from "./Avatar.svelte";
  import Composer, { type Intent } from "./Composer.svelte";
  import Icon from "./Icon.svelte";
  import Message from "./Message.svelte";

  let { address, ondetails }: { address: string; ondetails: () => void } = $props();

  const room = $derived(isRoom(address) ? chat.rooms.get(address) : undefined);
  const conversation = $derived(chat.conversations.find((item) => item.with === address));
  const timeline = $derived(chat.timelines.get(address));
  const items = $derived(timeline?.items ?? []);
  const presence = $derived(chat.presences.get(address));
  const typing = $derived((chat.typing.get(address) ?? []).map((item) => item.name));
  const joined = $derived(!isRoom(address) || !!conversation?.joined);
  const seenUpTo = $derived(items.findLastIndex((item) => item.id === conversation?.peer_read));

  /** The first message that was unread when the conversation was opened. */
  // svelte-ignore state_referenced_locally
  let unreadLeft = chat.unreadAtOpen;
  let firstUnread = $state<string | null>(null);
  $effect(() => {
    if (!timeline || timeline.loading || unreadLeft === 0) return;
    const unread = items.filter((item) => item.struct !== NOTICE && authorOf(item) !== chat.me);
    firstUnread = unread.at(-unreadLeft)?.id ?? null;
    unreadLeft = 0;
  });

  const subtitle = $derived.by(() => {
    if (typing.length > 0) {
      return t(typing.length === 1 ? "typingOne" : "typingMany", { names: typing.join(", ") });
    }
    if (isRoom(address)) return room?.topic || address;
    if (!presence) return address;
    if (presence.show === "offline") {
      return presence.last ? t("lastSeen", { time: moment(presence.last) }) : t("offlineState");
    }
    return presence.text || t(presence.show as Key);
  });

  let intent = $state.raw<Intent | null>(null);
  let composer = $state<Composer>();
  let dragging = $state(false);

  // ---- Scrolling: stay at the end while there, and in place otherwise ----

  let viewport = $state<HTMLElement>();
  let content = $state<HTMLElement>();
  let atEnd = $state(true);

  function onscroll() {
    if (!viewport) return;
    atEnd = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight < 60;
    if (viewport.scrollTop < 300) void older();
  }

  function toEnd() {
    viewport?.scrollTo({ top: viewport.scrollHeight });
  }

  // Pictures and fonts change the height as well as messages do.
  $effect(() => {
    if (!content || !viewport) return;
    const observer = new ResizeObserver(() => atEnd && toEnd());
    observer.observe(content);
    observer.observe(viewport);
    return () => observer.disconnect();
  });

  async function older() {
    if (!viewport || !timeline?.more || timeline.loading) return;
    const fromEnd = viewport.scrollHeight - viewport.scrollTop;
    await chat.loadMore(address);
    await tick();
    viewport.scrollTop = viewport.scrollHeight - fromEnd;
  }

  async function jump(id: string) {
    for (
      let page = 0;
      page < 10 && !items.some((item) => item.id === id) && timeline?.more;
      page++
    ) {
      await older();
    }
    const element = document.getElementById(`m-${id}`);
    element?.scrollIntoView({ block: "center" });
    element?.animate([{ background: "var(--lamp-wash)" }, {}], 1500);
  }

  function recall() {
    const last = items.findLast(
      (item) => item.struct === MESSAGE && authorOf(item) === chat.me && !!text(item, "this"),
    );
    if (last && !last.pending) intent = { kind: "edit", item: last };
  }

  function original(item: Item): Item | undefined {
    const id = text(item, "reply");
    return id ? items.find((other) => other.id === id) : undefined;
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section
  ondragover={(event) => {
    event.preventDefault();
    dragging = joined;
  }}
  ondragleave={() => (dragging = false)}
  ondrop={(event) => {
    event.preventDefault();
    dragging = false;
    void composer?.attach(event.dataTransfer?.files);
  }}
>
  <header>
    <button class="icon back" aria-label={t("back")} onclick={() => chat.open(null)}>
      <Icon name="back" />
    </button>
    <button class="title plain" onclick={ondetails} title={t("details")}>
      <Avatar {address} size={36} lamp />
      <span class="names">
        <strong class="ellipsis">{chat.name(address)}</strong>
        <span class={["subtitle ellipsis", typing.length > 0 && "typing"]}>{subtitle}</span>
      </span>
    </button>
    <button class="icon" aria-label={t("details")} title={t("details")} onclick={ondetails}>
      <Icon name={isRoom(address) ? "people" : "info"} />
    </button>
  </header>

  <div class="viewport" bind:this={viewport} {onscroll}>
    <div class="content" bind:this={content} role="log" aria-label={chat.name(address)}>
      {#if timeline?.more}
        <button class="plain more" disabled={timeline.loading} onclick={older}>
          {t("loadMore")}
        </button>
      {/if}
      {#each items as item, index (item.id)}
        {#if !sameDay(items[index - 1]?.time, item.time)}
          <div class="day"><span>{day(item.time)}</span></div>
        {/if}
        {#if item.id === firstUnread}<div class="day new"><span>{t("newMessages")}</span></div>{/if}
        {#if item.struct === MESSAGE}
          <Message
            {item}
            continued={item.id !== firstUnread && continues(items[index - 1], item)}
            original={original(item)}
            seen={index <= seenUpTo}
            onreply={(item) => (intent = { kind: "reply", item })}
            onedit={(item) => (intent = { kind: "edit", item })}
            onjump={jump}
          />
        {:else if item.struct === INVITE}
          <div class="notice invite">
            <p>{chat.preview(item)}</p>
            {#if text(item, "this")}<p class="muted">{text(item, "this")}</p>{/if}
          </div>
        {:else}
          <p class="notice">
            {chat.describe(item)}{text(item, "reason") ? `: ${text(item, "reason")}` : ""}
          </p>
        {/if}
      {/each}
    </div>
  </div>
  {#if !atEnd}
    <button class="icon end" aria-label={t("toEnd")} title={t("toEnd")} onclick={toEnd}>
      <Icon name="down" />
    </button>
  {/if}

  {#if !joined}
    <div class="closed">
      {#if room || conversation?.last?.struct === INVITE}
        <button class="primary" onclick={() => chat.attempt(chat.join(address))}>
          {t("join")}
        </button>
      {:else}
        <span>{t("notInRoom")}</span>
      {/if}
      {#if conversation}
        <button onclick={() => chat.attempt(chat.hide(address))}>{t("closeChat")}</button>
      {/if}
    </div>
  {:else if room?.role === "visitor"}
    <p class="closed">{t("visitorOnly")}</p>
  {:else}
    <Composer
      bind:this={composer}
      {address}
      {intent}
      ondone={() => {
        intent = null;
        atEnd = true;
        toEnd();
      }}
      onrecall={recall}
    />
  {/if}
  {#if dragging}<div class="drop">{t("dropHere")}</div>{/if}
</section>

<style>
  section {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--panel);
  }
  header {
    display: flex;
    align-items: center;
    height: 3.75rem;
    padding: 0 0.75rem;
    border-bottom: 1px solid var(--line);
  }
  .title {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 0.75rem;
    min-width: 0;
    padding: 0.3rem 0.5rem;
    text-align: left;
  }
  .title:hover:not(:disabled) {
    background: none;
  }
  .names {
    display: grid;
    min-width: 0;
    line-height: 1.3;
  }
  .subtitle {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .subtitle.typing {
    color: var(--link);
  }
  .back {
    display: none;
  }
  .viewport {
    flex: 1;
    overflow-y: auto;
    overflow-anchor: none;
  }
  .content {
    display: flex;
    flex-direction: column;
    justify-content: end;
    min-height: 100%;
    padding: 1.25rem 0 1rem;
  }
  .more {
    align-self: center;
    color: var(--muted);
  }
  .day {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    margin: 0.9rem 1.25rem 0.2rem;
    color: var(--muted);
    font-size: 0.8rem;
  }
  .day::before,
  .day::after {
    content: "";
    flex: 1;
    height: 1px;
    background: var(--line);
  }
  .new {
    color: light-dark(#8a5a00, var(--lamp));
    font-weight: 600;
  }
  .new::before,
  .new::after {
    background: var(--lamp);
  }
  .notice {
    margin: 0.35rem 1.25rem 0.1rem 4.5rem;
    color: var(--muted);
    font-size: 0.87rem;
    overflow-wrap: anywhere;
  }
  .invite {
    color: var(--ink);
    font-size: 1rem;
  }
  .end {
    position: absolute;
    right: 1.25rem;
    bottom: 5rem;
    border: 1px solid var(--line);
    border-radius: 50%;
    background: var(--panel);
    box-shadow: 0 2px 8px var(--shadow);
  }
  .closed {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.75rem;
    padding: 1rem;
    border-top: 1px solid var(--line);
    color: var(--muted);
  }
  .drop {
    position: absolute;
    inset: 0.75rem;
    display: grid;
    place-items: center;
    border: 2px dashed var(--lamp);
    border-radius: 12px;
    background: color-mix(in srgb, var(--panel), transparent 12%);
    font-size: 1.15rem;
    pointer-events: none;
  }
  @media (max-width: 45rem) {
    .back {
      display: inline-grid;
    }
    .notice {
      margin-inline: 3.85rem 0.75rem;
    }
  }
</style>
