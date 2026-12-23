<script lang="ts">
  import { chat } from "../lib/chat.svelte";
  import { moment, t } from "../lib/i18n.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  let { oncompose, onsettings }: { oncompose: () => void; onsettings: () => void } = $props();

  let query = $state("");
  const matches = (address: string) =>
    `${chat.name(address)} ${address}`.toLowerCase().includes(query.trim().toLowerCase());
  const requests = $derived(chat.contacts.filter((item) => item.state === "incoming"));
  const conversations = $derived(chat.conversations.filter((item) => matches(item.with)));
  /** People with whom there is no conversation yet. */
  const others = $derived(
    chat.contacts.filter(
      (item) =>
        item.state === "mutual" &&
        matches(item.contact) &&
        !chat.conversations.some((conversation) => conversation.with === item.contact),
    ),
  );

  function typing(address: string): string {
    const names = (chat.typing.get(address) ?? []).map((item) => item.name);
    if (names.length === 0) return "";
    return t(names.length === 1 ? "typingOne" : "typingMany", { names: names.join(", ") });
  }
</script>

<nav>
  <header>
    <button class="me plain" onclick={onsettings} title={t("settings")}>
      <Avatar address={chat.me} size={36} lamp />
      <span class="who">
        <strong class="ellipsis">{chat.name(chat.me)}</strong>
        <span class="address ellipsis">{chat.me}</span>
      </span>
    </button>
    <button class="icon" onclick={oncompose} aria-label={t("newChat")} title={t("newChat")}>
      <Icon name="plus" />
    </button>
  </header>

  <div class="search">
    <input type="search" bind:value={query} placeholder={t("search")} aria-label={t("search")} />
  </div>

  {#if !chat.connected}<p class="offline" role="status">{t("offline")}</p>{/if}

  <div class="list">
    {#if requests.length > 0}
      <h3>{t("requests")}</h3>
      {#each requests as request (request.contact)}
        <div class="request">
          <Avatar address={request.contact} />
          <div class="text">
            <strong>{chat.name(request.contact)}</strong>
            <span class="address">{request.contact}</span>
            {#if request.note}<p>{request.note}</p>{/if}
            <div class="row">
              <button
                class="primary"
                onclick={() => chat.attempt(chat.subscribe(request.contact, "subscribed"))}
              >
                {t("accept")}
              </button>
              <button onclick={() => chat.attempt(chat.subscribe(request.contact, "unsubscribed"))}>
                {t("decline")}
              </button>
            </div>
          </div>
        </div>
      {/each}
    {/if}

    {#each conversations as item (item.with)}
      <button
        class={["conversation", item.joined === false && item.unread === 0 && "gone"]}
        aria-current={item.with === chat.current ? "page" : undefined}
        onclick={() => chat.open(item.with)}
      >
        <Avatar address={item.with} lamp />
        <span class="text">
          <span class="line">
            <strong class="ellipsis">{chat.name(item.with)}</strong>
            <time class="muted">{moment(item.last?.time)}</time>
          </span>
          <span class="line">
            <span class={["preview ellipsis", typing(item.with) && "typing"]}>
              {typing(item.with) || (item.last ? chat.preview(item.last) : "")}
            </span>
            {#if item.unread > 0}<span class="unread">{item.unread}</span>{/if}
          </span>
        </span>
      </button>
    {/each}

    {#each others as item (item.contact)}
      <button
        class="conversation"
        aria-current={item.contact === chat.current ? "page" : undefined}
        onclick={() => chat.open(item.contact)}
      >
        <Avatar address={item.contact} lamp />
        <span class="text">
          <strong class="ellipsis">{chat.name(item.contact)}</strong>
          <span class="preview ellipsis">
            {chat.presences.get(item.contact)?.text || item.contact}
          </span>
        </span>
      </button>
    {/each}

    {#if conversations.length + others.length + requests.length === 0}
      <p class="empty muted">{query ? t("nothingFound") : t("nothingHere")}</p>
    {/if}
  </div>
</nav>

<style>
  nav {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
    border-right: 1px solid var(--line);
  }
  header {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    height: 3.75rem;
    padding: 0 0.6rem;
  }
  .me {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 0.7rem;
    min-width: 0;
    padding: 0.35rem 0.4rem;
    text-align: left;
  }
  .who {
    display: grid;
    min-width: 0;
    line-height: 1.25;
  }
  .search {
    padding: 0 1rem 0.6rem;
  }
  .offline {
    padding: 0.4rem 1rem;
    background: var(--lamp-wash);
    font-size: 0.87rem;
  }
  .list {
    flex: 1;
    overflow-y: auto;
    padding: 0 0.6rem 0.6rem;
  }
  h3 {
    padding: 0.4rem 0.4rem 0;
  }
  .request {
    display: flex;
    gap: 0.75rem;
    padding: 0.6rem 0.5rem;
  }
  .request p {
    margin: 0.2rem 0;
    overflow-wrap: anywhere;
  }
  .request .row {
    margin-top: 0.4rem;
  }
  .conversation {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    width: 100%;
    padding: 0.5rem;
    border: 0;
    background: none;
    text-align: left;
  }
  .conversation[aria-current] {
    background: var(--raised);
  }
  .gone {
    opacity: 0.6;
  }
  .text {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .line {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
    min-width: 0;
  }
  time {
    flex: none;
    font-size: 0.78rem;
  }
  .preview {
    color: var(--muted);
    font-size: 0.9rem;
  }
  .typing {
    color: var(--link);
  }
  .unread {
    flex: none;
    min-width: 1.35rem;
    padding: 0 0.4rem;
    border-radius: 1rem;
    background: var(--lamp);
    color: var(--lamp-ink);
    font-size: 0.78rem;
    font-weight: 700;
    line-height: 1.35rem;
    text-align: center;
  }
  .empty {
    padding: 1.5rem 0.75rem;
    text-align: center;
  }
</style>
