<script lang="ts">
  // A small round button next to a "Plugins" heading: looks for plugins installed since Pulsar started.
  import { rescanPlugins, sound } from "./app.svelte";
</script>

<button
  class="rescan"
  class:spinning={sound.scanning}
  onclick={rescanPlugins}
  disabled={sound.scanning}
  aria-label="Look for new plugins"
  title={sound.scanning ? "Looking for plugins…" : "Look for new plugins"}
>
  <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M10 6a4 4 0 1 1-1.2-2.85M10 1.5v2.5H7.5" /></svg>
</button>

<style>
  .rescan {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border-radius: 7px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--tint);
    cursor: pointer;
  }
  .rescan:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.06);
  }
  .rescan:disabled {
    cursor: default;
  }
  svg {
    width: 11px;
    height: 11px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .spinning svg {
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
