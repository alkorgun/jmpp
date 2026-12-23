<!-- The panel at the side: a room and its members, or a person. -->
<script lang="ts">
  import { untrack } from "svelte";
  import * as api from "../lib/api";
  import { chat } from "../lib/chat.svelte";
  import { t } from "../lib/i18n.svelte";
  import { atLeast, isRoom, outranks, type Member, type Role } from "../lib/protocol";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  let { address, onclose }: { address: string; onclose: () => void } = $props();

  const name = $derived(chat.name(address));
  const room = $derived(isRoom(address) ? chat.rooms.get(address) : undefined);
  const contact = $derived(chat.contact(address));
  const profile = $derived(chat.profiles.get(address));
  const joined = $derived(chat.conversations.find((item) => item.with === address)?.joined);
  const manages = $derived(atLeast(room?.role, "admin"));

  // svelte-ignore state_referenced_locally
  let alias = $state(contact?.name ?? "");
  let invitee = $state("");
  let form = $state(untrack(() => settings()));
  // The settings may change while the panel is open.
  $effect(() => {
    form = settings();
  });

  function settings() {
    return {
      name: room?.name ?? "",
      topic: room?.topic ?? "",
      open: room?.access === "open",
      listed: !!room?.listed,
    };
  }

  const run = (work: () => Promise<unknown>, question?: string) => () => {
    if (!question || confirm(question)) void chat.attempt(work());
  };

  function configure(event: SubmitEvent) {
    event.preventDefault();
    const { open, ...rest } = form;
    void chat.attempt(chat.roomRequest("config", { ...rest, access: open ? "open" : "invite" }));
  }

  async function invite(event: SubmitEvent) {
    event.preventDefault();
    if (await chat.attempt(chat.roomRequest("invite", { this: chat.complete(invitee) })))
      invitee = "";
  }

  function rename(event: SubmitEvent) {
    event.preventDefault();
    void chat.attempt(api.iq("set", "jmpp:roster", undefined, { contact: address, name: alias }));
  }

  async function block() {
    await api.iq("set", "jmpp:block#add", undefined, { this: address });
    await chat.hide(address);
  }

  const members = $derived(chat.members.map((member) => ({ member, available: choices(member) })));

  /** What may be done to a member, given one's own role. */
  function choices(member: Member): { role: Role | "none"; label: string }[] {
    if (member.address === chat.me || !outranks(room?.role, member.role)) return [];
    if (member.role === "banned") return [{ role: "none", label: t("unban") }];
    const owner = room?.role === "owner";
    const all: { role: Role | "none"; label: string; only?: boolean }[] = [
      { role: "owner", label: t("makeOwner"), only: owner },
      { role: "admin", label: t("makeAdmin"), only: owner },
      { role: "member", label: t("makeMember") },
      { role: "visitor", label: t("makeVisitor") },
      { role: "none", label: t("kick") },
      { role: "banned", label: t("ban") },
    ];
    return all.filter((choice) => choice.role !== member.role && choice.only !== false);
  }
</script>

<aside>
  <header>
    <h2>{t("details")}</h2>
    <button class="icon" aria-label={t("close")} onclick={onclose}><Icon name="close" /></button>
  </header>
  <div class="content stack">
    <div class="card">
      <Avatar {address} size={72} lamp />
      <strong>{name}</strong>
      <span class="address">{address}</span>
      {#if profile?.bio}<p>{profile.bio}</p>{/if}
    </div>

    {#if isRoom(address)}
      {#if manages}
        <form class="stack" onsubmit={configure}>
          <label class="field">
            {t("roomName")}<input bind:value={form.name} required maxlength="100" />
          </label>
          <label class="field">
            {t("topic")}<textarea bind:value={form.topic} maxlength="1000" rows="2"></textarea>
          </label>
          <label class="check">
            <input type="checkbox" bind:checked={form.open} />{t("roomOpen")}
          </label>
          <label class="check">
            <input type="checkbox" bind:checked={form.listed} />{t("roomListed")}
          </label>
          <button>{t("save")}</button>
        </form>
      {:else if room?.topic}
        <p>{room.topic}</p>
      {/if}
      {#if joined}
        {#if manages || (room?.access === "open" && atLeast(room.role, "member"))}
          <form class="line" onsubmit={invite}>
            <input
              bind:value={invitee}
              required
              placeholder={t("addressHint")}
              aria-label={t("invite")}
            />
            <button>{t("invite")}</button>
          </form>
        {/if}
        <h3>{t("members")}: {chat.members.filter((member) => member.role !== "banned").length}</h3>
        <ul>
          {#each members as { member, available } (member.address)}
            <li class={{ banned: member.role === "banned" }}>
              <Avatar address={member.address} name={member.nick} size={32} lamp />
              <button
                class="plain who"
                disabled={member.address === chat.me}
                title={member.address}
                onclick={() => chat.open(member.address)}
              >
                <span class="ellipsis">{member.nick}</span>
                {#if member.role !== "member"}<span class="role">{t(member.role)}</span>{/if}
              </button>
              {#if available.length > 0}
                <select
                  value=""
                  aria-label="{member.nick}: {t(member.role)}"
                  onchange={(event) => {
                    const role = event.currentTarget.value;
                    event.currentTarget.value = "";
                    void chat.attempt(chat.roomRequest("role", { this: member.address, role }));
                  }}
                >
                  <option value="" disabled hidden>⋯</option>
                  {#each available as choice (choice.role)}
                    <option value={choice.role}>{choice.label}</option>
                  {/each}
                </select>
              {/if}
            </li>
          {/each}
        </ul>
        <button
          class="danger"
          onclick={run(() => chat.roomRequest("leave"), t("leaveSure", { name }))}
        >
          {t("leave")}
        </button>
        {#if room?.role === "owner"}
          <button
            class="danger"
            onclick={run(() => chat.roomRequest("destroy"), t("destroySure", { name }))}
          >
            {t("destroy")}
          </button>
        {/if}
      {/if}
    {:else if address !== chat.me}
      {#if contact?.state === "mutual"}
        <form class="line" onsubmit={rename}>
          <input
            bind:value={alias}
            maxlength="64"
            placeholder={t("rename")}
            aria-label={t("rename")}
          />
          <button>{t("save")}</button>
        </form>
        <button
          onclick={run(() => chat.subscribe(address, "unsubscribed"), t("removeSure", { name }))}
        >
          {t("removeContact")}
        </button>
      {:else if contact?.state === "outgoing"}
        <button disabled>{t("requestSent")}</button>
      {:else}
        <button class="primary" onclick={run(() => chat.subscribe(address, "subscribe"))}>
          {t("addContact")}
        </button>
      {/if}
      <button onclick={run(() => chat.hide(address))}>{t("closeChat")}</button>
      <button class="danger" onclick={run(block, t("blockSure", { name }))}>{t("block")}</button>
    {/if}
  </div>
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
    border-left: 1px solid var(--line);
  }
  header {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    height: 3.75rem;
    padding: 0 0.75rem 0 1.25rem;
    border-bottom: 1px solid var(--line);
  }
  .content {
    align-content: start;
    padding: 1.25rem;
    overflow-y: auto;
  }
  .card {
    display: grid;
    justify-items: center;
    gap: 0.2rem;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .card strong {
    margin-top: 0.5rem;
    font-size: 1.1rem;
  }
  .line {
    display: flex;
    gap: 0.5rem;
  }
  ul {
    display: grid;
    gap: 0.15rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    min-width: 0;
  }
  .who {
    display: flex;
    flex: 1;
    align-items: baseline;
    gap: 0.5rem;
    min-width: 0;
    padding: 0.4rem;
    text-align: left;
  }
  .who:disabled {
    opacity: 1;
  }
  .role {
    flex: none;
    color: var(--muted);
    font-size: 0.8rem;
  }
  .banned .who {
    text-decoration: line-through;
  }
  select {
    flex: none;
    width: 2.4rem;
    padding: 0.2rem;
    border-color: transparent;
    appearance: none;
    text-align: center;
    cursor: pointer;
  }
  select:hover {
    background: var(--raised);
  }
</style>
