<script lang="ts">
  // Pick the instrument and set the volume. Used in sheets and in Settings.
  import RescanPlugins from "./RescanPlugins.svelte";
  import Segmented from "./Segmented.svelte";
  import { chooseInstrument, getPiano, played, setTouch, setVolume, showError, sound } from "./app.svelte";
  import { engine, type InstrumentInfo } from "./engine";

  // Plugins (Surge XT and the like) get their own group, after the sounds that come with Pulsar.
  const sounds = $derived(sound.instruments.filter((i) => i.kind !== "plugin"));
  const plugins = $derived(sound.instruments.filter((i) => i.kind === "plugin"));

  const hasPiano = $derived(sound.instruments.some((i) => i.kind === "soundfont"));

  const kindLabel = (i: InstrumentInfo) =>
    sound.loading === i.id ? "Loading…" : i.kind === "builtin" ? "Built-in" : i.kind === "plugin" ? "Plugin" : "SoundFont";

  function editPlugin() {
    engine.openPluginEditor().catch((e) => showError(String(e)));
  }

  const touchHelp = {
    light: "Soft presses come out louder. Good for light keys and weak fingers.",
    normal: "Exactly what your keyboard sends.",
    heavy: "You have to play harder to get loud.",
    fixed: "Every note at the same loudness.",
  };
</script>

<div class="panel">
  {#snippet choice(instrument: InstrumentInfo)}
    <button
      role="radio"
      aria-checked={sound.current === instrument.id}
      class:on={sound.current === instrument.id}
      class:loading={sound.loading === instrument.id}
      disabled={sound.loading !== null && sound.loading !== instrument.id}
      onclick={() => chooseInstrument(instrument.id)}
    >
      <span class="name">{instrument.name}</span>
      <span class="kind">{kindLabel(instrument)}</span>
    </button>
  {/snippet}
  <div class="list" role="radiogroup" aria-label="Instrument">
    {#if sound.instruments.length && !hasPiano}
      <button
        class="piano"
        class:busy={sound.piano !== null}
        style:--done="{(sound.piano ?? 0) * 100}%"
        disabled={sound.piano !== null}
        onclick={getPiano}
        title="YDP Grand, by FreePats and Zenph Studios (CC BY 3.0)"
      >
        <span class="name">{sound.piano === null ? "Get a grand piano" : sound.piano < 1 ? "Downloading…" : "Unpacking…"}</span>
        <span class="mono">{sound.piano === null ? "37 MB" : `${Math.round(sound.piano * 100)}%`}</span>
      </button>
    {/if}
    {#each sounds as instrument (instrument.id)}{@render choice(instrument)}{/each}
    <span class="group">Plugins <RescanPlugins /></span>
    {#each plugins as instrument (instrument.id)}
      {@render choice(instrument)}
      {#if sound.current === instrument.id && sound.loading === null}
        <button class="edit" onclick={editPlugin}>Edit sound… <span>(opens {instrument.name})</span></button>
      {/if}
    {:else}
      <span class="none">{sound.scanning ? "Looking for plugins…" : "No plugins found"}</span>
    {/each}
  </div>
  <button class="add" onclick={() => engine.openSoundsFolder()}>Add sounds… <span>(drop .sf2 files in the folder)</span></button>

  <div class="touch">
    <div class="touch-row">
      <span>Touch</span>
      <Segmented
        label="Touch sensitivity"
        value={sound.touch}
        onchange={setTouch}
        options={[
          { value: "light", label: "Light" },
          { value: "normal", label: "Normal" },
          { value: "heavy", label: "Heavy" },
          { value: "fixed", label: "Fixed" },
        ]}
      />
    </div>
    <div class="touch-help">
      {touchHelp[sound.touch]}
      {#if played.lastNote}<span class="mono">Last note: vel {played.lastNote.velocity}</span>{/if}
    </div>
  </div>

  <label class="volume">
    <span>Volume</span>
    <input
      type="range"
      min="-40"
      max="6"
      step="0.5"
      value={sound.volume}
      oninput={(e) => setVolume(Number(e.currentTarget.value))}
      style:--fill="{((sound.volume + 40) / 46) * 100}%"
    />
    <span class="mono db">{sound.volume.toFixed(1)} dB</span>
  </label>
</div>

<style>
  .panel {
    display: grid;
    gap: 12px;
  }
  .list {
    display: grid;
    gap: 4px;
  }
  .list button {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid transparent;
    background: rgba(255, 255, 255, 0.04);
    color: var(--snow);
    font: inherit;
    font-size: 14px;
    text-align: left;
    cursor: pointer;
  }
  .list button:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.08);
  }
  .list button.on {
    border-color: rgba(127, 212, 255, 0.55);
    background: rgba(127, 212, 255, 0.12);
  }
  .list button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .list button.loading {
    background: linear-gradient(90deg, rgba(127, 212, 255, 0.05), rgba(127, 212, 255, 0.22), rgba(127, 212, 255, 0.05));
    background-size: 200% 100%;
    animation: shimmer 1.1s linear infinite;
  }
  .name {
    font-weight: 500;
  }
  .group {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 8px 2px 0;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--mist);
  }
  .list .edit {
    justify-content: flex-start;
    gap: 8px;
    padding: 7px 12px;
    margin-left: 12px;
    background: transparent;
    border-color: var(--line);
    color: var(--tint);
    font-size: 13px;
  }
  .list .edit span {
    color: var(--mist);
    font-size: 12px;
  }
  .kind {
    font-size: 12px;
    color: var(--mist);
  }
  .none {
    padding: 4px 2px;
    font-size: 12px;
    color: var(--mist);
  }
  .list .piano {
    position: relative;
    overflow: hidden;
    border-color: color-mix(in srgb, var(--tint) 45%, transparent);
    color: var(--tint);
  }
  .list .piano.busy {
    opacity: 1;
  }
  .list .piano > * {
    position: relative;
  }
  .list .piano::before {
    content: "";
    position: absolute;
    inset: 0;
    width: var(--done);
    background: color-mix(in srgb, var(--tint) 18%, transparent);
    transition: width 200ms ease-out;
  }
  .add {
    justify-self: start;
    padding: 4px 2px;
    border: 0;
    background: transparent;
    color: var(--pulse);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .add span {
    color: var(--mist);
    font-size: 12px;
  }
  .touch {
    display: grid;
    gap: 8px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
    font-size: 13px;
  }
  .touch-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .touch-help {
    display: grid;
    gap: 4px;
    font-size: 12px;
    line-height: 1.4;
    color: var(--mist);
  }
  .touch-help .mono {
    color: var(--tint);
  }
  .volume {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
  }
  .volume input {
    flex: 1;
  }
  .db {
    width: 7ch;
    text-align: right;
    color: var(--mist);
    font-size: 12px;
  }
  input[type="range"] {
    appearance: none;
    height: 18px;
    margin: 0;
    background: transparent;
    cursor: pointer;
  }
  input[type="range"]::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(to right, var(--pulse) var(--fill), var(--slate) var(--fill));
  }
  input[type="range"]::-webkit-slider-thumb {
    appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -6px;
    border-radius: 50%;
    background: var(--snow);
  }
  @keyframes shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: -100% 0;
    }
  }
</style>
