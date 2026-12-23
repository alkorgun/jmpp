<script lang="ts">
  import { chat } from "../lib/chat.svelte";
  import { isRoom } from "../lib/protocol";
  import Lamp from "./Lamp.svelte";

  interface Props {
    address: string;
    name?: string;
    size?: number;
    lamp?: boolean;
  }
  let { address, name, size = 40, lamp = false }: Props = $props();

  const url = $derived(chat.avatar(address));
  const label = $derived(name || chat.name(address));
  const letters = $derived(
    label
      .split(/[\s._-]+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((word) => [...word][0]?.toUpperCase() ?? "")
      .join(""),
  );
  /** The same address has the same colour everywhere. */
  const hue = $derived([...address].reduce((sum, c) => (sum * 31 + c.charCodeAt(0)) % 360, 7));
  /** Only contacts tell. Not knowing is not the same as being offline. */
  const show = $derived(chat.presences.get(address)?.show);
</script>

<span class={["avatar", isRoom(address) && "room"]} style:--size="{size}px" style:--hue={hue}>
  {#if url}
    <img src={url} alt="" width={size} height={size} />
  {:else}
    <span class="letters" aria-hidden="true">{isRoom(address) ? "#" : letters}</span>
  {/if}
  {#if lamp && show}
    <span class="lamp"><Lamp {show} /></span>
  {/if}
</span>

<style>
  .avatar {
    position: relative;
    display: block;
    flex: none;
    width: var(--size);
    height: var(--size);
  }
  img,
  .letters {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    border-radius: 50%;
    object-fit: cover;
  }
  .room .letters {
    border-radius: 28%;
  }
  .letters {
    background: light-dark(oklch(0.87 0.055 var(--hue)), oklch(0.38 0.055 var(--hue)));
    color: light-dark(oklch(0.36 0.07 var(--hue)), oklch(0.9 0.05 var(--hue)));
    font-weight: 600;
    font-size: calc(var(--size) * 0.38);
  }
  .lamp {
    position: absolute;
    right: -4px;
    bottom: -3px;
  }
</style>
