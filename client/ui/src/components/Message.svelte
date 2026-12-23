<script lang="ts">
  import { chat } from "../lib/chat.svelte";
  import { clock, t } from "../lib/i18n.svelte";
  import { atLeast, authorOf, filesOf, isRoom, peerOf, text } from "../lib/protocol";
  import type { Item } from "../lib/timeline";
  import Attachment from "./Attachment.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";

  interface Props {
    item: Item;
    /** Belongs to the message above. */
    continued: boolean;
    /** The message that this one answers, if it is on the screen. */
    original?: Item;
    seen: boolean;
    onreply: (item: Item) => void;
    onedit: (item: Item) => void;
    onjump: (id: string) => void;
  }
  let { item, continued, original, seen, onreply, onedit, onjump }: Props = $props();

  const QUICK = ["👍", "❤️", "😂", "😮", "😢", "🔥", "👎", "🎉"];

  const author = $derived(authorOf(item));
  const mine = $derived(author === chat.me);
  const name = $derived(text(item, "nick") || chat.name(author));
  const body = $derived(text(item, "this"));
  const files = $derived(filesOf(item));
  const reply = $derived(text(item, "reply"));
  const action = $derived(body.startsWith("/me ") ? body.slice(4) : null);
  const retracted = $derived(!!item.state?.retracted);
  const failed = $derived(item.state?.failed);
  const reactions = $derived(Object.entries(item.state?.reactions ?? {}));
  const peer = $derived(peerOf(item, chat.me));
  const moderator = $derived(isRoom(peer) && atLeast(chat.rooms.get(peer)?.role, "admin"));
  const active = $derived(!item.pending && !failed && !retracted);

  let picking = $state(false);

  function react(reaction: string) {
    picking = false;
    void chat.react(item, reaction);
  }

  function retract() {
    if (confirm(t("retractSure"))) void chat.retract(item);
  }
</script>

<article id="m-{item.id}" class={{ continued, mine, pending: item.pending }}>
  <div class="gutter">
    {#if continued}
      <time class="hover">{clock(item.time)}</time>
    {:else}
      <Avatar address={author} {name} size={36} />
    {/if}
  </div>
  <div class="body">
    {#if !continued}
      <header>
        <strong title={author}>{name}</strong>
        <time datetime={item.time}>{clock(item.time)}</time>
      </header>
    {/if}
    {#if reply && !retracted}
      <button class="quote" onclick={() => onjump(reply)}>
        {#if original}
          <strong>{text(original, "nick") || chat.name(authorOf(original))}</strong>
          <span class="ellipsis">
            {original.state?.retracted
              ? t("retracted")
              : text(original, "this") || filesOf(original)[0]?.name}
          </span>
        {:else}
          <span>{t("unknownMessage")}</span>
        {/if}
      </button>
    {/if}
    {#if retracted}
      <p class="muted"><em>{t("retracted")}</em></p>
    {:else if action !== null}
      <p class="text action">* {name} <RichText source={action} /></p>
    {:else if body}
      <div class="text"><RichText source={body} /></div>
    {/if}
    {#each files as file (file.url)}<div class="attachment"><Attachment {file} /></div>{/each}
    {#if failed}
      <p class="failed" role="alert">
        {t("failed", { text: failed.text })}
        <button class="plain" onclick={() => chat.repost(peer, item)}>{t("retry")}</button>
      </p>
    {/if}
    {#if reactions.length > 0}
      <div class="reactions">
        {#each reactions as [reaction, authors] (reaction)}
          <button
            class={{ own: authors.includes(chat.me) }}
            aria-pressed={authors.includes(chat.me)}
            title={authors.map((address) => chat.name(address)).join(", ")}
            onclick={() => react(reaction)}
          >
            {reaction}
            {authors.length}
          </button>
        {/each}
      </div>
    {/if}
  </div>
  <div class="marks">
    {#if item.state?.edited}<span title={clock(item.state.edited)}>{t("edited")}</span>{/if}
    {#if mine && !failed && !retracted}
      {#if item.pending}
        <span title={t("sending")}><Icon name="clock" size={15} /></span>
      {:else if seen}
        <span class="seen" title={t("read")}><Icon name="checks" size={17} /></span>
      {:else if !isRoom(peer)}
        <span title={t("sent")}><Icon name="check" size={15} /></span>
      {/if}
    {/if}
  </div>
  {#if active}
    <div class={["tools", { picking }]}>
      {#if picking}
        {#each QUICK as reaction (reaction)}
          <button class="icon" onclick={() => react(reaction)}>{reaction}</button>
        {/each}
      {/if}
      <button
        class="icon"
        aria-label={t("react")}
        title={t("react")}
        aria-expanded={picking}
        onclick={() => (picking = !picking)}
      >
        <Icon name="smile" size={18} />
      </button>
      <button class="icon" aria-label={t("reply")} title={t("reply")} onclick={() => onreply(item)}>
        <Icon name="reply" size={18} />
      </button>
      {#if mine && body}
        <button class="icon" aria-label={t("edit")} title={t("edit")} onclick={() => onedit(item)}>
          <Icon name="pencil" size={18} />
        </button>
      {/if}
      {#if mine || moderator}
        <button class="icon" aria-label={t("retract")} title={t("retract")} onclick={retract}>
          <Icon name="trash" size={18} />
        </button>
      {/if}
    </div>
  {/if}
</article>

<style>
  article {
    position: relative;
    display: grid;
    grid-template-columns: 2.5rem minmax(0, 1fr) auto;
    gap: 0 0.75rem;
    padding: 0.15rem 1.25rem;
    margin-top: 0.7rem;
  }
  article.continued {
    margin-top: 0;
  }
  article:hover,
  article:focus-within {
    background: color-mix(in srgb, var(--raised), transparent 35%);
  }
  .gutter {
    display: grid;
    justify-items: end;
    align-content: start;
  }
  .gutter time {
    font-size: 0.68rem;
    line-height: 1.375rem;
    white-space: nowrap;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
  }
  .mine header strong {
    color: light-dark(#8a5a00, var(--lamp));
  }
  time,
  .marks {
    color: var(--muted);
    font-size: 0.76rem;
  }
  .hover {
    opacity: 0;
  }
  article:hover .hover {
    opacity: 1;
  }
  .text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .action {
    font-style: italic;
  }
  .pending .text {
    opacity: 0.6;
  }
  .attachment {
    margin: 0.3rem 0;
  }
  .quote {
    display: flex;
    gap: 0.5rem;
    max-width: 100%;
    margin: 0.1rem 0;
    padding: 0.1rem 0.6rem;
    border: 0;
    border-left: 2px solid var(--lamp);
    border-radius: 0;
    background: none;
    color: var(--muted);
    font-size: 0.88rem;
    text-align: left;
  }
  .quote strong {
    flex: none;
  }
  .failed {
    color: var(--danger);
    font-size: 0.88rem;
  }
  .reactions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    margin: 0.25rem 0;
  }
  .reactions button {
    padding: 0.05rem 0.5rem;
    border-radius: 1rem;
    font-size: 0.87rem;
  }
  .reactions .own {
    border-color: var(--lamp);
    background: var(--lamp-wash);
  }
  .marks {
    display: flex;
    align-items: start;
    gap: 0.35rem;
    padding-top: 0.25rem;
  }
  .seen {
    color: light-dark(#a86b00, var(--lamp));
  }
  .tools {
    position: absolute;
    top: -1.1rem;
    right: 1rem;
    z-index: 1;
    display: flex;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--panel);
    box-shadow: 0 2px 8px var(--shadow);
    opacity: 0;
    pointer-events: none;
  }
  article:hover .tools,
  article:focus-within .tools,
  .tools.picking {
    opacity: 1;
    pointer-events: auto;
  }
  .tools .icon {
    width: 2rem;
    height: 2rem;
  }
  @media (max-width: 45rem) {
    article {
      padding-inline: 0.75rem;
      gap: 0 0.6rem;
    }
    .tools.picking {
      flex-wrap: wrap;
      max-width: 18rem;
    }
  }
</style>
