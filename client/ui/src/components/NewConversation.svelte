<script lang="ts">
  import * as api from "../lib/api";
  import { chat } from "../lib/chat.svelte";
  import { t } from "../lib/i18n.svelte";
  import type { Room } from "../lib/protocol";
  import Avatar from "./Avatar.svelte";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const TABS = ["person", "browse", "room"] as const;
  let tab = $state<(typeof TABS)[number]>("person");

  let person = $state("");
  let note = $state("");
  let address = $state("");
  let room = $state({ name: "", topic: "", open: true, listed: true });
  let byAddress = $state("");
  const list = api.iq<Room[]>("get", "jmpp:room#list");

  const roomAddress = (raw: string) => `#${chat.complete(raw.trim().replace(/^#/, ""))}`;

  async function finish(work: Promise<unknown>) {
    if (await chat.attempt(work)) onclose();
  }

  function write(event: SubmitEvent) {
    event.preventDefault();
    const target = chat.complete(person);
    if ((event.submitter as HTMLButtonElement | null)?.value === "add") {
      void finish(chat.subscribe(target, "subscribe", note.trim()));
      return;
    }
    // Make sure that there is somebody before opening an empty page.
    void finish(api.iq("get", "jmpp:profile", target).then(() => chat.open(target)));
  }

  function create(event: SubmitEvent) {
    event.preventDefault();
    const { name, topic, open, listed } = room;
    const config = { name, topic, listed, access: open ? "open" : "invite" };
    void finish(chat.createRoom(roomAddress(address), config));
  }

  function join(event: SubmitEvent) {
    event.preventDefault();
    void finish(chat.join(roomAddress(byAddress)));
  }
</script>

<Modal title={t("newChat")} {onclose}>
  <div class="tabs" role="tablist">
    {#each TABS as name (name)}
      <button role="tab" class="plain" aria-selected={tab === name} onclick={() => (tab = name)}>
        {name === "room" ? `+ ${t("room")}` : t(name)}
      </button>
    {/each}
  </div>

  {#if tab === "person"}
    <form class="stack" onsubmit={write}>
      <label class="field">
        {t("addressOf")}
        <input
          bind:value={person}
          required
          placeholder={t("addressHint")}
          autocapitalize="none"
          spellcheck="false"
        />
      </label>
      <label class="field">{t("note")}<input bind:value={note} maxlength="500" /></label>
      <div class="row">
        <button class="primary" value="write">{t("startChat")}</button>
        <button value="add">{t("addContact")}</button>
      </div>
    </form>
  {:else if tab === "browse"}
    <div class="stack">
      {#await list then rooms}
        {#each rooms as item (item.address)}
          <div class="room">
            <Avatar address={item.address} name={item.name} />
            <div class="text">
              <strong>{item.name}</strong> <span class="muted">{item.members}</span>
              {#if item.topic}<p class="ellipsis muted">{item.topic}</p>{/if}
            </div>
            <button onclick={() => finish(chat.join(item.address))}>{t("join")}</button>
          </div>
        {:else}
          <p class="muted">{t("noRooms")}</p>
        {/each}
      {:catch error}
        <p class="muted">{error.text}</p>
      {/await}
      <form class="join" onsubmit={join}>
        <input
          bind:value={byAddress}
          required
          placeholder={t("joinHint")}
          aria-label={t("joinHint")}
          autocapitalize="none"
          spellcheck="false"
        />
        <button>{t("join")}</button>
      </form>
    </div>
  {:else}
    <form class="stack" onsubmit={create}>
      <label class="field">
        {t("roomName")}<input bind:value={room.name} required maxlength="100" />
      </label>
      <label class="field">
        {t("roomAddress")}
        <span class="prefixed">
          <span class="address">#</span>
          <input
            bind:value={address}
            required
            pattern="[A-Za-z0-9._\-]+"
            autocapitalize="none"
            spellcheck="false"
          />
          <span class="address">@{chat.config?.domain}</span>
        </span>
      </label>
      <label class="field">{t("topic")}<input bind:value={room.topic} maxlength="1000" /></label>
      <label class="check"><input type="checkbox" bind:checked={room.open} />{t("roomOpen")}</label>
      <label class="check">
        <input type="checkbox" bind:checked={room.listed} />{t("roomListed")}
      </label>
      <div class="row"><button class="primary">{t("create")}</button></div>
    </form>
  {/if}
</Modal>

<style>
  .tabs {
    display: flex;
    gap: 0.25rem;
    margin: 0 -0.5rem 1rem;
    border-bottom: 1px solid var(--line);
  }
  .tabs button {
    border-radius: var(--radius) var(--radius) 0 0;
    border-bottom: 2px solid transparent;
  }
  .tabs button[aria-selected="true"] {
    border-bottom-color: var(--lamp);
    font-weight: 600;
  }
  .room {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .join {
    display: flex;
    gap: 0.5rem;
    padding-top: 0.9rem;
    border-top: 1px solid var(--line);
  }
  .prefixed {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  .prefixed input {
    font-size: 1rem;
    color: var(--ink);
  }
</style>
