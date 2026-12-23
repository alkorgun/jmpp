<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    title: string;
    onclose: () => void;
    children: Snippet;
  }
  let { title, onclose, children }: Props = $props();

  function open(dialog: HTMLDialogElement) {
    dialog.showModal();
  }
</script>

<dialog {@attach open} {onclose} closedby="any" aria-label={title}>
  <header>
    <h2>{title}</h2>
    <form method="dialog">
      <button class="icon" aria-label={t("close")}><Icon name="close" /></button>
    </form>
  </header>
  <div class="content">{@render children()}</div>
</dialog>

<style>
  dialog {
    width: min(30rem, calc(100vw - 1.5rem));
    max-height: min(44rem, calc(100dvh - 1.5rem));
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
    color: var(--ink);
    box-shadow: 0 16px 48px var(--shadow);
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
  }
  dialog::backdrop {
    background: rgb(10 15 20 / 0.45);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0.8rem 0.8rem 0.6rem 1.25rem;
  }
  .content {
    padding: 0.25rem 1.25rem 1.25rem;
    overflow-y: auto;
  }
</style>
