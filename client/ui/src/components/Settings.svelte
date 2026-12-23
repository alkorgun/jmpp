<script lang="ts">
  import * as api from "../lib/api";
  import { chat } from "../lib/chat.svelte";
  import { LANGUAGES, locale, moment, t, type Key, type Language } from "../lib/i18n.svelte";
  import type { Profile, Session, Show } from "../lib/protocol";
  import { applyTheme, theme, type Theme } from "../lib/theme";
  import Avatar from "./Avatar.svelte";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const SHOWS: Show[] = ["online", "chat", "away", "xa", "dnd"];
  const profile = chat.profiles.get(chat.me);
  let name = $state(profile?.name ?? "");
  let bio = $state(profile?.bio ?? "");
  let show = $state(chat.status.show);
  let status = $state(chat.status.text);
  let sessions = $state.raw<Session[]>([]);
  let blocked = $state.raw<string[]>([]);
  let passwords = $state({ old: "", new: "" });
  let look = $state<Theme>(theme());
  let picker: HTMLInputElement;

  const supported = "Notification" in window;
  let permission = $state(supported ? Notification.permission : "denied");
  let notifications = $state(localStorage.getItem("notifications") === "on");

  async function load() {
    [sessions, blocked] = await Promise.all([
      api.iq<Session[]>("get", "jmpp:session"),
      api.iq<string[]>("get", "jmpp:block"),
    ]);
  }
  void chat.attempt(load());

  async function saveProfile(data: Partial<Profile>) {
    chat.profiles.set(chat.me, await api.iq<Profile>("set", "jmpp:profile", undefined, data));
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    const saved = await chat.attempt(saveProfile({ name, bio }));
    if (saved && (await chat.setStatus(show, status.trim()))) onclose();
  }

  async function changeAvatar() {
    const file = picker.files?.[0];
    picker.value = "";
    if (!file) return;
    const square = await crop(file);
    const { url } = await api.upload("avatar", square, "avatar.webp");
    await saveProfile({ avatar: url });
  }

  /** Avatars are small squares, whatever the camera thinks. */
  async function crop(file: File, size = 256): Promise<Blob> {
    const image = await createImageBitmap(file);
    const side = Math.min(image.width, image.height);
    const canvas = new OffscreenCanvas(size, size);
    const context = canvas.getContext("2d");
    if (!context) return file;
    const [x, y] = [(image.width - side) / 2, (image.height - side) / 2];
    context.drawImage(image, x, y, side, side, 0, 0, size, size);
    const type = "image/webp";
    const blob = await canvas.convertToBlob({ type, quality: 0.9 });
    return blob;
  }

  async function changePassword(event: SubmitEvent) {
    event.preventDefault();
    if (!(await chat.attempt(api.iq("set", "jmpp:account#password", undefined, passwords)))) return;
    passwords = { old: "", new: "" };
    chat.say(t("passwordChanged"));
    await load();
  }

  async function toggleNotifications() {
    if (notifications && permission === "default")
      permission = await Notification.requestPermission();
    notifications &&= permission === "granted";
    localStorage.setItem("notifications", notifications ? "on" : "off");
  }
</script>

<Modal title={t("settings")} {onclose}>
  <div class="sections">
    <form class="stack" onsubmit={save}>
      <div class="row">
        <Avatar address={chat.me} size={64} />
        <button type="button" onclick={() => picker.click()}>{t("avatar")}</button>
        {#if chat.profiles.get(chat.me)?.avatar}
          <button
            type="button"
            class="plain"
            onclick={() => chat.attempt(saveProfile({ avatar: null }))}
          >
            {t("avatarRemove")}
          </button>
        {/if}
        <input
          bind:this={picker}
          type="file"
          accept="image/*"
          hidden
          onchange={() => chat.attempt(changeAvatar())}
        />
      </div>
      <label class="field">{t("displayName")}<input bind:value={name} maxlength="64" /></label>
      <label class="field">
        {t("bio")}<textarea bind:value={bio} maxlength="500" rows="2"></textarea>
      </label>
      <div class="pair">
        <label class="field">
          {t("availability")}
          <select bind:value={show}>
            {#each SHOWS as option (option)}<option value={option}>
                {t(option as Key)}
              </option>{/each}
          </select>
        </label>
        <label class="field">{t("statusText")}<input bind:value={status} maxlength="200" /></label>
      </div>
      <div class="row"><button class="primary">{t("save")}</button></div>
    </form>

    <section class="stack">
      <h3>{t("appearance")}</h3>
      <div class="pair">
        <label class="field">
          {t("theme")}
          <select bind:value={look} onchange={() => applyTheme(look)}>
            <option value="auto">{t("themeAuto")}</option>
            <option value="light">{t("themeLight")}</option>
            <option value="dark">{t("themeDark")}</option>
          </select>
        </label>
        <label class="field">
          {t("language")}
          <select
            value={locale.language}
            onchange={(event) => locale.set(event.currentTarget.value as Language)}
          >
            {#each Object.entries(LANGUAGES) as [code, title] (code)}
              <option value={code}>{title}</option>
            {/each}
          </select>
        </label>
      </div>
      <label class="check">
        <input
          type="checkbox"
          bind:checked={notifications}
          disabled={permission === "denied"}
          onchange={toggleNotifications}
        />
        {t("notifications")}
        {#if permission === "denied"}<span class="muted">({t("notificationsBlocked")})</span>{/if}
      </label>
    </section>

    <section class="stack">
      <h3>{t("devices")}</h3>
      {#each sessions as session (session.id)}
        <div class="item">
          <span>
            {session.resource}
            <span class="muted">
              {session.current ? t("thisDevice") : moment(session.last_seen)}
            </span>
          </span>
          {#if !session.current}
            <button
              onclick={() =>
                chat.attempt(
                  api.iq("set", "jmpp:session#close", undefined, { this: session.id }).then(load),
                )}
            >
              {t("endSession")}
            </button>
          {/if}
        </div>
      {/each}
    </section>

    {#if blocked.length > 0}
      <section class="stack">
        <h3>{t("blocked")}</h3>
        {#each blocked as address (address)}
          <div class="item">
            <span class="address">{address}</span>
            <button
              onclick={() =>
                chat.attempt(
                  api.iq("set", "jmpp:block#remove", undefined, { this: address }).then(load),
                )}
            >
              {t("unblock")}
            </button>
          </div>
        {/each}
      </section>
    {/if}

    <form class="stack" onsubmit={changePassword}>
      <h3>{t("security")}</h3>
      <input type="text" autocomplete="username" value={chat.me} hidden readonly />
      <div class="pair">
        <label class="field">
          {t("oldPassword")}
          <input
            type="password"
            bind:value={passwords.old}
            required
            autocomplete="current-password"
          />
        </label>
        <label class="field">
          {t("newPassword")}
          <input
            type="password"
            bind:value={passwords.new}
            required
            minlength="8"
            autocomplete="new-password"
          />
        </label>
      </div>
      <div class="row"><button>{t("changePassword")}</button></div>
    </form>

    <button class="danger" onclick={() => chat.attempt(chat.logout())}>{t("logout")}</button>
  </div>
</Modal>

<style>
  .sections {
    display: grid;
    gap: 1.6rem;
  }
  .pair {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
    gap: 0.75rem;
  }
  .item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }
</style>
