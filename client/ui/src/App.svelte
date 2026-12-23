<script lang="ts">
  import Conversation from "./components/Conversation.svelte";
  import Details from "./components/Details.svelte";
  import Login from "./components/Login.svelte";
  import NewConversation from "./components/NewConversation.svelte";
  import Settings from "./components/Settings.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import { chat } from "./lib/chat.svelte";
  import { locale, t } from "./lib/i18n.svelte";

  let composing = $state(false);
  let configuring = $state(false);
  let details = $state(false);

  void chat.start();

  $effect(() => {
    document.documentElement.lang = locale.language;
  });
</script>

<svelte:head>
  <title>{chat.unread > 0 ? `(${chat.unread}) JMPP` : "JMPP"}</title>
</svelte:head>

{#if chat.phase === "login"}
  <Login />
{:else if chat.phase === "ready"}
  <div class={["layout", chat.current && "open", chat.current && details && "details"]}>
    <Sidebar oncompose={() => (composing = true)} onsettings={() => (configuring = true)} />
    {#if chat.current}
      {#key chat.current}
        <Conversation address={chat.current} ondetails={() => (details = !details)} />
        {#if details}<Details address={chat.current} onclose={() => (details = false)} />{/if}
      {/key}
    {:else}
      <div class="nothing">
        <img src="/lamp.svg" alt="" width="96" height="96" />
        <p>{t("pickOne")}</p>
      </div>
    {/if}
  </div>
  {#if composing}<NewConversation onclose={() => (composing = false)} />{/if}
  {#if configuring}<Settings onclose={() => (configuring = false)} />{/if}
{/if}

{#if chat.toast}
  <button class="toast" onclick={() => (chat.toast = null)}>
    <span role="alert">{chat.toast}</span>
  </button>
{/if}

<style>
  .layout {
    display: grid;
    grid-template-columns: 20rem minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    height: 100%;
  }
  .layout.details {
    grid-template-columns: 20rem minmax(0, 1fr) 19rem;
  }
  .nothing {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 1rem;
    color: var(--muted);
  }
  .nothing img {
    opacity: 0.45;
    filter: grayscale(1);
  }
  .toast {
    position: fixed;
    bottom: 1.5rem;
    left: 50%;
    z-index: 10;
    max-width: min(32rem, calc(100vw - 2rem));
    border: 0;
    background: var(--ink);
    color: var(--panel);
    box-shadow: 0 6px 24px var(--shadow);
    translate: -50% 0;
  }
  .toast:hover:not(:disabled) {
    background: var(--ink);
  }
  @media (max-width: 70rem) {
    .layout.details {
      grid-template-columns: 20rem minmax(0, 1fr);
    }
    .layout.details > :global(aside) {
      position: fixed;
      inset: 0 0 0 auto;
      z-index: 5;
      width: min(20rem, 100vw);
      box-shadow: 0 0 40px var(--shadow);
    }
  }
  @media (max-width: 45rem) {
    .layout,
    .layout.details {
      grid-template-columns: minmax(0, 1fr);
    }
    .layout.open > :global(nav),
    .nothing {
      display: none;
    }
  }
</style>
