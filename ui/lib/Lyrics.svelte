<script lang="ts">
  // Lyrics while practicing, in the style of Apple Music: big bold lines, the one being sung bright and
  // filling syllable by syllable, the others dim and soft, the column gliding up as the song moves on.
  // With more than one singer, as in Apple Music's duets, the second sings from the right (a third from the
  // left again, and so on), the name shows where the voice changes, and lines sung at once are lit together.
  import { lyricsAt, type LyricLine, type Sung } from "./lyrics";

  let { lines, time, singers = [] }: { lines: LyricLine[]; time: number; singers?: string[] } = $props();

  const now = $derived(lyricsAt(lines, time));
  const current = $derived(now.current);
  const duet = $derived(singers.length > 1);
  /** The singer's name over a line where the voice changes (breaks don't count as anyone). */
  function nameOver(i: number): string | null {
    const line = lines[i];
    if (!duet || line.instrumental) return null;
    const before = lines.slice(0, i).findLast((l) => !l.instrumental);
    return before?.singer === line.singer ? null : (singers[line.singer] ?? null);
  }
  let rows: HTMLParagraphElement[] = $state([]);
  /** The line being sung always sits in the second slot (the column starts a slot down), with the line before
   *  it above, fading out, and what's next below. Before the first line, that line waits in the same slot. */
  const offset = $derived.by(() => {
    const row = rows[Math.max(0, current)];
    return row && rows[0] ? row.offsetTop - rows[0].offsetTop : 0;
  });

  /** 0 to 1: how far the song has got through this syllable. */
  function fill(s: Sung): number {
    return Math.min(1, Math.max(0, (time - s.time) / Math.max(0.05, s.end - s.time)));
  }
</script>

<div class="lyrics" aria-hidden="true">
  <div class="column" style:transform="translateY({-offset}px)">
    {#each lines as line, i (i)}
      {@const lit = now.lit.has(i)}
      {@const name = nameOver(i)}
      <p
        class="line"
        class:active={lit}
        class:sung={!lit && i < current}
        class:near={lit || Math.abs(i - Math.max(0, current)) <= 2}
        class:right={duet && line.singer % 2 === 1}
        bind:this={rows[i]}
      >
        {#if name}<span class="singer">{name}</span>{/if}
        {#if line.instrumental}
          <!-- A break: three dots fill one after another, breathing, then shrink away as the words return. -->
          {@const p = fill(line.syllables[0])}
          <span class="dots" style:--out={p > 0.92 ? Math.max(0, (1 - p) / 0.08) : 1}>
            <span class="breath" class:on={lit && p < 1}>
              {#each [0, 1, 2] as d (d)}<span class="dot" style:--lit={Math.min(1, Math.max(0, p * 3 - d))}></span>{/each}
            </span>
          </span>
        {:else}
          {#each line.syllables as s, j (j)}<span class="syllable" style:--fill={fill(s)}>{s.text}</span
            >{#if !s.joined}{" "}{/if}{/each}
        {/if}
      </p>
    {/each}
  </div>
</div>

<style>
  .lyrics {
    height: 176px;
    overflow: hidden;
    pointer-events: none;
    /* The lines fade in at the bottom and out at the top, like the Apple Music sheet. */
    mask-image: linear-gradient(to bottom, transparent 0, #000 18%, #000 70%, transparent 100%);
  }
  .column {
    /* One line's height: the slot above the sung line, where the line before it fades out. */
    padding-top: 46px;
    transition: transform 650ms cubic-bezier(0.22, 1, 0.36, 1);
    will-change: transform;
  }
  .line {
    margin: 0 0 10px;
    font-size: 30px;
    font-weight: 750;
    letter-spacing: -0.025em;
    line-height: 1.18;
    opacity: 0.38;
    filter: blur(1.6px);
    transform: scale(0.97);
    transform-origin: left center;
    transition:
      opacity 450ms ease,
      filter 450ms ease,
      transform 650ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .line.right {
    text-align: right;
    transform-origin: right center;
  }
  .singer {
    display: block;
    margin-bottom: 2px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    line-height: 1.4;
    color: rgba(255, 255, 255, 0.55);
  }
  .line:not(.near) {
    opacity: 0;
  }
  .line.sung {
    opacity: 0.28;
  }
  .line.active {
    opacity: 1;
    filter: none;
    transform: none;
  }
  /* Each syllable fills with white from the left as it's sung, with a soft edge. */
  .syllable {
    --edge: 6%;
    background: linear-gradient(
      90deg,
      #fff calc(var(--fill) * (100% + var(--edge) * 2) - var(--edge) * 2),
      rgba(255, 255, 255, 0.34) calc(var(--fill) * (100% + var(--edge) * 2))
    );
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }
  .dots {
    display: inline-flex;
    align-items: center;
    height: 1.18em;
    transform: scale(var(--out));
    transform-origin: left center;
    transition: transform 120ms linear;
  }
  .breath {
    display: inline-flex;
    gap: 12px;
    transform-origin: left center;
  }
  .breath.on {
    animation: breathe 2.6s ease-in-out infinite;
  }
  .dot {
    width: 13px;
    height: 13px;
    border-radius: 50%;
    background: rgba(255, 255, 255, calc(0.3 + 0.7 * var(--lit)));
    box-shadow: 0 0 calc(var(--lit) * 14px) rgba(255, 255, 255, calc(var(--lit) * 0.35));
  }
  @keyframes breathe {
    50% {
      transform: scale(1.14);
    }
  }
  .line.active .syllable {
    text-shadow: 0 0 22px rgba(255, 255, 255, calc(var(--fill) * 0.18));
  }
</style>
