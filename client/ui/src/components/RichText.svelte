<script lang="ts">
  import { tokenize } from "../lib/richtext";

  let { source }: { source: string } = $props();
  const tokens = $derived(tokenize(source));
</script>

<!-- White space counts here, so the markup has none of its own. -->
{#each tokens as token, index (index)}{#if token.kind === "link"}<a
      href={token.href}
      target="_blank"
      rel="noopener noreferrer"
    >
      {token.text}
    </a>{:else if token.kind === "block"}<pre>{token.text}</pre>{:else if token.kind === "code"}<code>
      {token.text}
    </code>{:else if token.kind === "bold"}<strong>
      {token.text}
    </strong>{:else if token.kind === "italic"}<em>
      {token.text}
    </em>{:else if token.kind === "strike"}<s>{token.text}</s>{:else}{token.text}{/if}{/each}

<style>
  code,
  pre {
    font-family: var(--mono);
    font-size: 0.88em;
    background: var(--raised);
    border-radius: 5px;
  }
  code {
    padding: 0.1em 0.35em;
  }
  pre {
    margin: 0.3rem 0;
    padding: 0.6rem 0.8rem;
    overflow-x: auto;
    white-space: pre;
  }
</style>
