<script lang="ts">
  import { ApiError } from "../lib/api";
  import { chat } from "../lib/chat.svelte";
  import { t } from "../lib/i18n.svelte";

  let mode = $state<"login" | "register">("login");
  let user = $state("");
  let password = $state("");
  let error = $state("");
  let busy = $state(false);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = "";
    try {
      await chat.enter(mode, user, password);
    } catch (problem) {
      error = problem instanceof ApiError ? problem.text : String(problem);
    } finally {
      busy = false;
    }
  }
</script>

<main>
  <form onsubmit={submit} class="stack">
    <div class="sign">
      <img src="/lamp.svg" alt="" width="72" height="72" />
      <h1>JMPP</h1>
      <p class="muted">{t("tagline")}</p>
    </div>
    <label class="field">
      {t("user")}
      <!-- svelte-ignore a11y_autofocus -->
      <input
        bind:value={user}
        required
        autofocus
        autocomplete="username"
        autocapitalize="none"
        spellcheck="false"
      />
    </label>
    <label class="field">
      {t("password")}
      <input
        type="password"
        bind:value={password}
        required
        minlength={mode === "register" ? 8 : undefined}
        placeholder={mode === "register" ? t("passwordHint") : ""}
        autocomplete={mode === "register" ? "new-password" : "current-password"}
      />
    </label>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <button class="primary" disabled={busy}>{t(mode)}</button>
    {#if chat.config?.registration}
      <button
        type="button"
        class="plain"
        onclick={() => {
          mode = mode === "login" ? "register" : "login";
          error = "";
        }}
      >
        {mode === "login" ? t("toRegister") : t("toLogin")}
      </button>
    {/if}
    {#if chat.config}
      <p class="server">{t("serverIs", { domain: chat.config.domain })}</p>
    {/if}
  </form>
</main>

<style>
  main {
    display: grid;
    place-items: center;
    height: 100%;
    padding: 1.5rem;
    overflow-y: auto;
    /* The light of the lamp above the form. */
    background: radial-gradient(
        38rem 26rem at 50% 24%,
        color-mix(in srgb, var(--lamp), transparent 80%),
        transparent
      )
      var(--bg);
  }
  form {
    width: min(21rem, 100%);
  }
  .sign {
    display: grid;
    justify-items: center;
    margin-bottom: 0.75rem;
  }
  h1 {
    margin-top: 0.5rem;
    font-family: var(--mono);
    font-size: 1.9rem;
    letter-spacing: 0.02em;
  }
  .error {
    color: var(--danger);
  }
  .server {
    text-align: center;
    font-size: 0.87rem;
    color: var(--muted);
  }
</style>
