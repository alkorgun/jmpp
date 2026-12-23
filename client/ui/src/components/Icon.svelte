<script lang="ts" module>
  const PATHS = {
    plus: "M12 5v14M5 12h14",
    gear: "M4 7h10M18 7h2M4 17h2M10 17h10M16 5v4M8 15v4",
    back: "M15 5l-7 7 7 7",
    close: "M6 6l12 12M18 6L6 18",
    send: "M4 12l16-7-5 15-3.5-6z",
    clip: "M8 12.5l5.5-5.5a3 3 0 0 1 4.2 4.2l-7.5 7.5a5 5 0 0 1-7-7L10.5 4.5",
    reply: "M10 6l-6 5 6 5v-3.5c5 0 8 1.5 10 5 0-6-4-9-10-9z",
    pencil: "M5 19l1-4L16 5l3 3L9 18z",
    trash: "M5 7h14M10 7V4.5h4V7M7 7l1 12.5h8L17 7M10.5 10.5v5.5M13.5 10.5v5.5",
    smile:
      "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17M8.5 14c1.8 2.6 5.2 2.6 7 0M9 9.5v.5M15 9.5v.5",
    people:
      "M9 11.5a3.2 3.2 0 1 0 0-6.4 3.2 3.2 0 0 0 0 6.4M3.5 19c0-3 2.2-5 5.5-5s5.5 2 5.5 5M15.5 5.5a3 3 0 0 1 0 5.7M17 14.3c2.2.5 3.5 2.2 3.5 4.7",
    info: "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17M12 11v5.5M12 7.7v.3",
    down: "M6 10l6 6 6-6",
    check: "M5 12.5l4.5 4.5L19 7.5",
    checks: "M2.5 12.5L7 17l8.5-9.5M11.5 16.5l.5.5 9-9.5",
    clock: "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17M12 7.5V12l3 2",
    file: "M7 3.5h7l4 4v13H7zM14 3.5v4h4",
  };
  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  let { name, size = 20 }: { name: IconName; size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
  <path d={PATHS[name]} />
</svg>

<style>
  svg {
    display: block;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.7;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
