<!-- Presence is a lamp: lit, dimmed, red or out. -->
<script lang="ts">
  import { t, type Key } from "../lib/i18n.svelte";
  import type { Show } from "../lib/protocol";

  let { show, size = 14 }: { show: Show; size?: number } = $props();
  const label = $derived(t((show === "offline" ? "offlineState" : show) as Key));
</script>

<svg class={show} width={size} height={size} viewBox="0 0 16 16" role="img" aria-label={label}>
  <title>{label}</title>
  <path class="glass" d="M8 1.2a4.9 4.9 0 0 0-2.7 9V12h5.4v-1.8a4.9 4.9 0 0 0-2.7-9Z" />
  <path class="base" d="M6 14.3h4" />
</svg>

<style>
  svg {
    display: block;
    flex: none;
    overflow: visible;
  }
  .glass {
    fill: var(--panel);
    stroke: var(--muted);
    stroke-width: 1.2;
  }
  .base {
    stroke: var(--muted);
    stroke-width: 1.6;
    stroke-linecap: round;
  }
  .online .glass,
  .chat .glass {
    fill: var(--lamp);
    stroke: color-mix(in oklab, var(--lamp), black 22%);
  }
  .online,
  .chat {
    filter: drop-shadow(0 0 3px color-mix(in srgb, var(--lamp), transparent 45%));
  }
  .away .glass {
    fill: color-mix(in oklab, var(--lamp), var(--panel) 62%);
  }
  .xa .glass {
    fill: color-mix(in oklab, var(--lamp), var(--panel) 85%);
  }
  .dnd .glass {
    fill: #d9402f;
    stroke: #9c2618;
  }
</style>
