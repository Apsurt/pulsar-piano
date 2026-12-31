<script lang="ts">
  // The song as sheet music, engraved by LilyPond. A light follows the song across the page, the page turns by
  // itself, and noteheads show what's due, hit and missed. Click anywhere to go there; scroll to look around.
  import { onMount, untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { live } from "./live";
  import type { Chord, Practice } from "./practice";
  import { bands, momentAt, moments, place, scrollFor, type Engraving, type Moment } from "./sheetMusic";
  import { songs, trackCss, type Song } from "./songs";

  let {
    practice,
    song,
    songId,
    tracks,
    lyrics,
    names,
  }: {
    practice: Practice;
    song: Song;
    songId: string;
    /** The tracks to write down. */
    tracks: number[];
    lyrics: boolean;
    /** Every note's name on its head, on larger staves. */
    names: boolean;
  } = $props();

  let engraving = $state.raw<Engraving | null>(null);
  let error = $state<string | null>(null);
  let drawing = $state(true);

  let latest = 0;
  $effect(() => {
    const wanted = $state.snapshot(tracks);
    const words = lyrics;
    const named = names;
    const mine = ++latest;
    drawing = true;
    // Switching several tracks in a row draws once. (Untracked: a finished drawing mustn't start another.)
    const wait = untrack(() => engraving) ? 180 : 0;
    const timer = setTimeout(async () => {
      try {
        const drawn = await songs.engrave(songId, wanted, words, named);
        if (mine !== latest) return;
        engraving = drawn;
        error = null;
      } catch (e) {
        if (mine !== latest) return;
        engraving = null;
        error = String(e);
      }
      drawing = false;
    }, wait);
    return () => clearTimeout(timer);
  });

  let width = $state(0);
  let height = $state(0);
  /** Screen pixels per page unit. */
  const scale = $derived(engraving ? width / engraving.width : 1);
  const rows = $derived(engraving ? bands(engraving) : []);
  const path = $derived<Moment[]>(engraving ? moments(song, engraving) : []);

  let page = $state<HTMLDivElement>();
  let light = $state<HTMLDivElement>();
  let from = $state<HTMLDivElement>();
  let to = $state<HTMLDivElement>();

  /** The noteheads of each of the song's notes, and how each note was last drawn. */
  let heads: SVGElement[][] = [];
  let shown: string[] = [];
  let systems: SVGElement[] = [];

  $effect(() => {
    if (!engraving || !page) return;
    systems = [...page.querySelectorAll<SVGElement>("svg.system")];
    heads = practice.notes.map(() => []);
    shown = [];
    for (const head of page.querySelectorAll<SVGElement>(".note")) {
      const ids = head.dataset.n!.split(" ").map(Number);
      for (const id of ids) heads[id]?.push(head);
      head.style.setProperty("--track", trackCss(practice.notes[ids[0]]?.track ?? 0));
    }
  });

  /** Where the page is scrolled to, in pixels (live.look: where you scrolled it yourself). */
  let scroll = 0;
  let settled = false;
  let system = -1;

  function look(e: WheelEvent) {
    if (!engraving) return;
    const step = e.deltaMode === WheelEvent.DOM_DELTA_LINE ? 32 : 1;
    const most = Math.max(0, engraving.height * scale - height);
    live.look = {
      to: Math.min(most, Math.max(0, (live.look?.to ?? scroll) + e.deltaY * step)),
      at: performance.now(),
    };
  }

  /** The song time at a place on the screen: the start of the nearest note there. */
  export function pick(clientX: number, clientY: number): number | null {
    if (!engraving || !page) return null;
    const box = page.getBoundingClientRect();
    const y = (clientY - box.top) / scale;
    const row = rows.findIndex((r) => y < r.bottom);
    const moment = momentAt(path, row, (clientX - box.left) / scale);
    if (!moment) return null;
    // Written and played times can be a hair apart: start right on the note.
    const near = practice.noteStarts.reduce(
      (best, s) => (Math.abs(s - moment.time) < Math.abs(best - moment.time) ? s : best),
      Infinity,
    );
    return Math.abs(near - moment.time) < 0.15 ? near : moment.time;
  }

  /** Goes to the note you clicked. */
  function go(e: PointerEvent) {
    const time = e.button ? null : pick(e.clientX, e.clientY);
    if (time === null) return;
    practice.seek(time);
    live.look = null;
  }

  /** What a note looks like now. */
  function looks(i: number, waiting: Chord | null): string {
    const n = practice.notes[i];
    if (!practice.isActive(n)) return "off";
    if (n.state === "missed") return "missed";
    // The chord the song waits for, or whatever sounds now.
    const due = waiting
      ? n.state === "pending" && waiting.notes.includes(n)
      : n.start <= practice.time && n.end > practice.time;
    if (due) return "due";
    return n.state === "hit" || (practice.mode === "listen" && n.end <= practice.time) ? "hit" : "";
  }

  function frame(dt: number) {
    if (!engraving || !light || !page || !path.length || !height) return;
    const at = place(path, practice.time);
    // While you set where the part ends, that's what to look at.
    const goal = live.edge ? place(path, live.edge.time - 0.001) : at;
    const target = scrollFor(engraving, goal, height / scale) * scale;
    const wanted = live.look ? live.look.to : target;
    scroll = settled ? scroll + (wanted - scroll) * (1 - Math.exp(-dt * (live.look ? 18 : 6))) : wanted;
    settled = true;
    page.style.transform = `translate3d(0, ${-scroll}px, 0)`;

    const { top, bottom } = engraving.systems[at.system];
    const reach = 14;
    light.style.transform = `translate3d(${at.x * scale}px, ${(top - reach) * scale}px, 0)`;
    light.style.height = `${(bottom - top + 2 * reach) * scale}px`;
    if (system !== at.system) {
      if (system >= 0) light.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 260, easing: "ease-out" });
      system = at.system;
    }
    // Not while you play: they distract.
    const marked = !practice.playing || !!live.look;
    mark(from, marked && practice.from > practice.firstNote + 0.001 ? practice.from : null);
    mark(to, marked && practice.to < practice.duration - 0.001 ? practice.to - 0.001 : null);

    // Only what's on screen is drawn: a long song is a very long page.
    systems.forEach((s, i) => {
      const seen = rows[i].bottom * scale > scroll - height * 0.5 && rows[i].top * scale < scroll + height * 1.5;
      if (s.style.display !== (seen ? "" : "none")) s.style.display = seen ? "" : "none";
    });

    const waiting = practice.waiting;
    for (let i = 0; i < heads.length; i++) {
      if (!heads[i].length) continue;
      const state = looks(i, waiting);
      if (shown[i] === state) continue;
      for (const head of heads[i]) {
        if (shown[i]) head.classList.remove(shown[i]);
        if (state) head.classList.add(state);
      }
      shown[i] = state;
    }
  }

  /** Puts a start or end line at a time, or hides it. */
  function mark(line: HTMLDivElement | undefined, time: number | null) {
    if (!line || !engraving) return;
    line.style.display = time === null ? "none" : "";
    if (time === null) return;
    const at = place(path, time);
    const { top, bottom } = engraving.systems[at.system];
    line.style.transform = `translate3d(${(at.x - 6) * scale}px, ${(top - 8) * scale}px, 0)`;
    line.style.height = `${(bottom - top + 16) * scale}px`;
  }

  onMount(() => {
    let last = performance.now();
    let raf = requestAnimationFrame(function tick(now) {
      frame(Math.min(0.1, (now - last) / 1000));
      last = now;
      raf = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(raf);
  });
</script>

<div class="sheet-music" transition:fade={{ duration: 200 }}>
  <!-- The seek bar does this from the keyboard. -->
  <div
    class="window"
    class:drawing={drawing && engraving}
    role="presentation"
    bind:clientWidth={width}
    bind:clientHeight={height}
    onwheel={look}
    onpointerdown={go}
  >
    {#if engraving}
      {@const box = `0 0 ${engraving.width} ${engraving.height}`}
      {#key engraving}
        <div class="page" bind:this={page} style:height="{engraving.height * scale}px" in:fade={{ duration: 320 }}>
          <!-- Drawn by LilyPond from the song's notes; there's no text from the song in it, only shapes. -->
          <svg class="glyphs" aria-hidden="true"><defs>{@html engraving.glyphs}</defs></svg>
          {#each engraving.systems as system, i (i)}
            <svg class="system" viewBox={box} aria-hidden="true">{@html system.music}</svg>
          {/each}
          <div class="mark from" bind:this={from}></div>
          <div class="mark to" bind:this={to}></div>
          <div class="light" class:behind={names} bind:this={light}></div>
        </div>
      {/key}
    {/if}
  </div>
  {#if !engraving}
    <div class="message" role="status">
      {#if error}
        <p>No sheet music for this song</p>
        <p class="why">{error}</p>
      {:else}
        <div class="staff" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i></div>
        <p>Writing the sheet music…</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .sheet-music {
    position: absolute;
    top: 64px;
    bottom: 54px;
    left: 24px;
    right: 24px;
    max-width: 1500px;
    margin: 0 auto;
  }
  .window {
    position: absolute;
    inset: 0;
    overflow: hidden;
    cursor: pointer;
    transition: opacity 200ms;
    mask-image: linear-gradient(transparent, #000 14px, #000 calc(100% - 28px), transparent);
  }
  .window.drawing {
    opacity: 0.45;
  }
  .page {
    position: relative;
    width: 100%;
    will-change: transform;
    color: rgba(242, 242, 247, 0.88);
  }
  .glyphs {
    position: absolute;
    width: 0;
    height: 0;
  }
  .system {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .system :global(.staff) {
    color: rgba(242, 242, 247, 0.3);
  }
  .system :global(.bar) {
    color: rgba(242, 242, 247, 0.45);
  }
  .system :global(.finger) {
    color: var(--mist);
  }
  .system :global(.lyric) {
    color: var(--tint);
  }
  .system :global(.note) {
    color: var(--track);
    transition: color 160ms;
  }
  .system :global(.note.hit) {
    color: color-mix(in srgb, var(--track) 40%, var(--snow));
  }
  .system :global(.note.missed) {
    color: color-mix(in srgb, var(--track) 30%, #46465a);
  }
  .system :global(.note.off) {
    opacity: 0.35;
  }
  .system :global(.note.due) {
    color: #fff;
    filter: drop-shadow(0 0 2px var(--track)) drop-shadow(0 0 5px var(--track));
    transition: none;
  }
  /* Names on the noteheads: dark on a filled one, in its colour inside a hollow one. */
  .system :global(.name text) {
    fill: #0b0b12;
    font-family: var(--sans);
    font-weight: 700;
  }
  .system :global(.name.hollow text) {
    fill: currentColor;
  }
  .system :global(.name ellipse) {
    fill: currentColor;
  }
  .system :global(.name.hollow ellipse) {
    fill: #0b0b12;
    stroke: currentColor;
  }
  .system :global(.name.missed:not(.hollow) text) {
    fill: var(--snow);
  }
  .light,
  .mark {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: none;
  }
  /* A blade of light with a wide, soft glow around it. */
  .light {
    width: 2px;
    margin-left: -1px;
    border-radius: 2px;
    background: linear-gradient(transparent, var(--tint) 14%, var(--tint) 86%, transparent);
    box-shadow: 0 0 14px 1px rgba(127, 212, 255, 0.55);
  }
  /* So it doesn't cross out the name you're about to read. */
  .light.behind {
    z-index: -1;
  }
  .light::before {
    content: "";
    position: absolute;
    inset: 0 -46px;
    background: radial-gradient(closest-side, rgba(127, 212, 255, 0.2), transparent);
  }
  .mark {
    width: 2px;
    border-radius: 2px;
    background: rgba(197, 236, 255, 0.75);
  }
  .mark.to {
    background: rgba(255, 181, 71, 0.7);
  }
  .message {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 6px;
    color: var(--mist);
    font-size: 14px;
    text-align: center;
    pointer-events: none;
  }
  .message p {
    margin: 0;
  }
  .why {
    max-width: 460px;
    font-size: 12px;
  }
  /* Five lines waiting for their notes, with a light passing over them. */
  .staff {
    display: grid;
    gap: 9px;
    width: min(420px, 60vw);
    margin-bottom: 18px;
    mask-image: linear-gradient(100deg, rgba(0, 0, 0, 0.25) 35%, #000 50%, rgba(0, 0, 0, 0.25) 65%);
    mask-size: 300% 100%;
    animation: pass 1.6s linear infinite;
  }
  .staff i {
    height: 1px;
    background: var(--tint);
  }
  @keyframes pass {
    from {
      mask-position: 100% 0;
    }
    to {
      mask-position: 0 0;
    }
  }
</style>
