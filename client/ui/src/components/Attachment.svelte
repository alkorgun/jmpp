<script lang="ts">
  import { chat } from "../lib/chat.svelte";
  import { bytes, t } from "../lib/i18n.svelte";
  import type { FileInfo } from "../lib/protocol";
  import Icon from "./Icon.svelte";

  let { file }: { file: FileInfo } = $props();

  const SHOWN = ["image/png", "image/jpeg", "image/webp", "image/gif"];
  const local = $derived(chat.localFile(file.url));
  const isImage = $derived(SHOWN.includes(file.mime));
  let agreed = $state(false);
  let broken = $state(false);

  /** Keeps the place, so that the conversation does not jump when the picture arrives. */
  const ratio = $derived(file.width && file.height ? `${file.width} / ${file.height}` : "auto");
</script>

{#if isImage && !broken && (local || agreed)}
  <a href={local ?? file.url} target="_blank" rel="noopener noreferrer">
    <img
      src={local ?? file.url}
      alt={file.name}
      style:aspect-ratio={ratio}
      width={file.width}
      loading="lazy"
      onerror={() => (broken = true)}
    />
  </a>
{:else if isImage && !broken}
  <button onclick={() => (agreed = true)}>
    {t("showImage", { domain: new URL(file.url).hostname })}
  </button>
{:else}
  <a class="file" href={local ?? file.url} target="_blank" rel="noopener noreferrer">
    <Icon name="file" size={26} />
    <span class="name">
      <span class="ellipsis">{file.name}</span>
      <span class="muted">{bytes(file.size)}</span>
    </span>
  </a>
{/if}

<style>
  img {
    display: block;
    max-width: min(100%, 24rem);
    max-height: 20rem;
    height: auto;
    border-radius: var(--radius);
    background: var(--raised);
    object-fit: contain;
  }
  .file {
    display: inline-flex;
    align-items: center;
    gap: 0.6rem;
    max-width: 100%;
    padding: 0.5rem 0.8rem;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    color: inherit;
    text-decoration: none;
  }
  .file:hover {
    background: var(--raised);
  }
  .name {
    display: grid;
    min-width: 0;
    line-height: 1.3;
  }
  .muted {
    font-size: 0.82rem;
  }
</style>
