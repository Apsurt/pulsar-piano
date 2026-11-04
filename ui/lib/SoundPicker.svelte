<script module lang="ts">
  import { engine, type SurgePatch } from "./engine";

  /** Surge's patches as last read, kept so the browser opens on them at once while they're read again. */
  let patchList: SurgePatch[] | null = null;
  let reading: Promise<SurgePatch[]> | null = null;
  /** Reads Surge's patch folders again (a patch saved in Surge since shows up); one read at a time. */
  export function readPatches(): Promise<SurgePatch[]> {
    reading ??= engine
      .surgePatches()
      .then((list) => (patchList = list))
      .catch(() => patchList ?? [])
      .finally(() => (reading = null));
    return reading;
  }
  export const lastPatches = () => patchList;
</script>

<script lang="ts">
  // A track's sound: the app's (the default), any instrument, or for Surge XT one of its patches. A chip
  // that opens a list right under it, so it works inside a sheet or a panel.
  import { sound as app } from "./app.svelte";
  import { SURGE_ID, type InstrumentInfo } from "./engine";
  import type { TrackSound } from "./songs";

  let {
    value,
    name,
    color,
    onchange,
  }: { value?: TrackSound; name: string; color: string; onchange: (sound: TrackSound | undefined) => void } = $props();

  let open = $state(false);
  /** Browsing Surge's patches rather than the instruments. */
  let browsing = $state(false);
  let query = $state("");
  let patches = $state<SurgePatch[]>([]);
  let openCategory = $state<string | null>(null);

  const sounds = $derived(app.instruments.filter((i) => i.kind !== "plugin"));
  const plugins = $derived(app.instruments.filter((i) => i.kind === "plugin"));
  const instrument = $derived(value ? app.instruments.find((i) => i.id === value.instrument) : undefined);
  const patchName = (id: string) => id.split("/").at(-1) ?? id;

  /** What the chip says. */
  const label = $derived.by(() => {
    if (!value) return { main: "App sound", sub: "" };
    if (value.patch) return { main: patchName(value.patch), sub: "Surge XT" };
    if (instrument) return { main: instrument.name, sub: instrument.kind === "plugin" ? "Its last sound" : "" };
    return { main: "Not installed", sub: value.instrument.replace(/^\w+:/, "") };
  });

  /** "Factory · Leads": a collection and the folders in it. */
  const categoryOf = (p: SurgePatch) => (p.category ? `${p.collection} · ${p.category}` : p.collection);
  const categories = $derived.by(() => {
    const out = new Map<string, SurgePatch[]>();
    for (const p of patches) {
      const c = categoryOf(p);
      if (!out.has(c)) out.set(c, []);
      out.get(c)!.push(p);
    }
    return [...out];
  });
  const matches = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    return patches.filter((p) => `${p.name} ${p.category}`.toLowerCase().includes(q)).slice(0, 60);
  });

  function toggle() {
    open = !open;
    browsing = false;
    query = "";
  }

  function pick(next: TrackSound | undefined) {
    open = false;
    browsing = false;
    const same = next?.instrument === value?.instrument && next?.patch === value?.patch;
    if (!same) onchange(next);
  }

  /** Reading the patch folders again right now. */
  let refreshing = $state(false);

  async function refresh() {
    refreshing = true;
    patches = await readPatches();
    refreshing = false;
  }

  /** Opens on the patches as last read (if any) and reads them again underneath. */
  async function browse() {
    browsing = true;
    patches = lastPatches() ?? [];
    const first = !patches.length;
    if (!first) openOnCurrent();
    await refresh();
    if (first) openOnCurrent();
  }

  /** Opens the folder of the track's patch, or else the first one. */
  function openOnCurrent() {
    const current = value?.patch ? patches.find((p) => p.id === value.patch) : undefined;
    openCategory = current ? categoryOf(current) : (categories[0]?.[0] ?? null);
  }

  const isOn = (i: InstrumentInfo) => value?.instrument === i.id && !value.patch;
</script>

<div class="picker" class:open>
  <button class="row" onclick={toggle} aria-expanded={open}>
    <span class="swatch" style:--color={color} aria-hidden="true"></span>
    <span class="track">{name}</span>
    <span class="chip" class:custom={!!value}>
      <span class="main">{label.main}</span>
      {#if label.sub}<span class="sub">{label.sub}</span>{/if}
      <svg viewBox="0 0 10 6" aria-hidden="true"><path d="M1 1l4 4 4-4" /></svg>
    </span>
  </button>

  {#if open && !browsing}
    <div class="list" role="radiogroup" aria-label="Sound for {name}">
      <button role="radio" aria-checked={!value} class:on={!value} onclick={() => pick(undefined)}>
        <span class="name">App sound</span><span class="kind">Follows Settings</span>
      </button>
      {#each sounds as i (i.id)}
        <button role="radio" aria-checked={isOn(i)} class:on={isOn(i)} onclick={() => pick({ instrument: i.id })}>
          <span class="name">{i.name}</span><span class="kind">{i.kind === "builtin" ? "Built-in" : "SoundFont"}</span>
        </button>
      {/each}
      {#if plugins.length}
        <span class="group">Plugins</span>
        {#each plugins as i (i.id)}
          <button role="radio" aria-checked={isOn(i)} class:on={isOn(i)} onclick={() => pick({ instrument: i.id })}>
            <span class="name">{i.name}</span><span class="kind">Its last sound</span>
          </button>
          {#if i.id === SURGE_ID}
            <button class="patches" class:on={!!value?.patch} onclick={browse}>
              {value?.patch ? `Patch: ${patchName(value.patch)}` : "Pick a Surge patch…"}
              <svg viewBox="0 0 6 10" aria-hidden="true"><path d="M1 1l4 4-4 4" /></svg>
            </button>
          {/if}
        {/each}
      {/if}
    </div>
  {/if}

  {#if open && browsing}
    <div class="browser">
      <div class="head">
        <button class="back" onclick={() => (browsing = false)} aria-label="Back to the instruments">
          <svg viewBox="0 0 6 10" aria-hidden="true"><path d="M5 1L1 5l4 4" /></svg>
        </button>
        <!-- svelte-ignore a11y_autofocus -->
        <input type="search" placeholder="Search Surge's patches" bind:value={query} autofocus />
        <button
          class="refresh"
          class:spinning={refreshing}
          onclick={refresh}
          disabled={refreshing}
          aria-label="Look for new patches"
          title="Look for new patches"
        >
          <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M10 6a4 4 0 1 1-1.2-2.85M10 1.5v2.5H7.5" /></svg>
        </button>
      </div>
      <div class="list" role="radiogroup" aria-label="Surge patches">
        {#snippet patch(p: SurgePatch, withCategory: boolean)}
          {@const on = value?.patch === p.id}
          <button role="radio" aria-checked={on} class:on onclick={() => pick({ instrument: SURGE_ID, patch: p.id })}>
            <span class="name">{p.name}</span>
            {#if withCategory}<span class="kind">{categoryOf(p)}</span>{/if}
          </button>
        {/snippet}
        {#if !patches.length}
          <span class="empty">{refreshing ? "Looking for Surge's patches…" : "No Surge patches found"}</span>
        {:else if query.trim()}
          {#each matches as p (p.id)}{@render patch(p, true)}{:else}
            <span class="empty">No patch called that</span>
          {/each}
        {:else}
          {#each categories as [category, list] (category)}
            <button
              class="category"
              aria-expanded={openCategory === category}
              onclick={() => (openCategory = openCategory === category ? null : category)}
            >
              <span>{category}</span><span class="count">{list.length}</span>
            </button>
            {#if openCategory === category}
              <div class="inside">{#each list as p (p.id)}{@render patch(p, false)}{/each}</div>
            {/if}
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .picker {
    display: grid;
    gap: 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 4px 6px 2px;
    border: 0;
    background: transparent;
    color: var(--snow);
    font: inherit;
    font-size: 14px;
    text-align: left;
    cursor: pointer;
  }
  .swatch {
    width: 10px;
    height: 10px;
    flex: none;
    border-radius: 50%;
    background: var(--color);
  }
  .track {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    max-width: 62%;
    padding: 5px 10px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--mist);
    font-size: 13px;
    transition: background 0.15s;
  }
  .row:hover .chip {
    background: rgba(255, 255, 255, 0.1);
  }
  .chip.custom {
    background: rgba(127, 212, 255, 0.14);
    color: var(--snow);
  }
  .chip .main {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip .sub {
    flex: none;
    font-size: 11px;
    color: var(--mist);
  }
  svg {
    flex: none;
    width: 9px;
    height: 9px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .open .row svg {
    transform: rotate(180deg);
  }
  .list {
    display: grid;
    gap: 3px;
    max-height: 300px;
    overflow-y: auto;
    padding: 2px;
  }
  .list button {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 8px 11px;
    border-radius: 10px;
    border: 1px solid transparent;
    background: rgba(255, 255, 255, 0.04);
    color: var(--snow);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .list button:hover {
    background: rgba(255, 255, 255, 0.08);
  }
  .list button.on {
    border-color: rgba(127, 212, 255, 0.55);
    background: rgba(127, 212, 255, 0.12);
  }
  .name {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .kind,
  .count {
    flex: none;
    font-size: 11px;
    color: var(--mist);
  }
  .group {
    margin: 6px 2px 0;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--mist);
  }
  .list .patches {
    margin-left: 12px;
    background: transparent;
    border-color: var(--line);
    color: var(--tint);
  }
  .list .category {
    background: transparent;
    color: var(--tint);
    font-weight: 500;
  }
  .list .category[aria-expanded="true"] {
    background: rgba(255, 255, 255, 0.05);
  }
  .inside {
    display: grid;
    gap: 3px;
    padding-left: 10px;
  }
  .browser {
    display: grid;
    gap: 6px;
  }
  .head {
    display: flex;
    gap: 6px;
  }
  .back {
    display: grid;
    place-items: center;
    width: 30px;
    flex: none;
    border-radius: 9px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--tint);
    cursor: pointer;
  }
  .back svg {
    width: 7px;
    height: 11px;
  }
  .refresh {
    display: grid;
    place-items: center;
    width: 30px;
    flex: none;
    border-radius: 9px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--tint);
    cursor: pointer;
  }
  .refresh:disabled {
    cursor: default;
  }
  .refresh svg {
    width: 12px;
    height: 12px;
  }
  .refresh.spinning svg {
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  input[type="search"] {
    flex: 1;
    min-width: 0;
    padding: 7px 10px;
    border-radius: 9px;
    border: 1px solid var(--line);
    background: rgba(255, 255, 255, 0.04);
    color: var(--snow);
    font: inherit;
    font-size: 13px;
  }
  input[type="search"]:focus {
    outline: none;
    border-color: rgba(127, 212, 255, 0.55);
  }
  .empty {
    padding: 8px 4px;
    font-size: 12px;
    color: var(--mist);
  }
</style>
