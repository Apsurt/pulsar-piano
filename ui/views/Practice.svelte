<script lang="ts">
  // Practicing a song. The stage draws the notes and the progress; this screen keeps just the song title,
  // a play prompt and the score in view. Mode, tracks, view and speed live in the Options sheet.
  import { onDestroy, onMount } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { fly } from "svelte/transition";
  import Lyrics from "../lib/Lyrics.svelte";
  import { lyricLines } from "../lib/lyrics";
  import ReviewPanel from "../lib/ReviewPanel.svelte";
  import Segmented from "../lib/Segmented.svelte";
  import Sheet from "../lib/Sheet.svelte";
  import SheetMusic from "../lib/SheetMusic.svelte";
  import TopBar from "../lib/TopBar.svelte";
  import SoundPicker from "../lib/SoundPicker.svelte";
  import { TrackSounds } from "../lib/trackSounds";
  import { nav, openEditor, practicePrefs, savePracticePrefs, showError } from "../lib/app.svelte";
  import { onAction, onFader, onStrip, StripSteps } from "../lib/controls";
  import { engine } from "../lib/engine";
  import { live, type SongView } from "../lib/live";
  import { Practice, type Mode } from "../lib/practice";
  import { addPass, expectedFor, keepTake, noTakes, review, type Take, type Takes } from "../lib/review";
  import { noteName } from "../lib/keyboard";
  import { KEYBOARD, octaveLabel, planOctaves } from "../lib/octave";
  import { songs, trackCss, type Song, type TrackSound } from "../lib/songs";

  let { song, songId }: { song: Song; songId: string } = $props();

  // A new screen is created per song, so the song is fixed for its lifetime.
  // svelte-ignore state_referenced_locally
  const practice = new Practice(song, practicePrefs.leadIn);
  practice.loop = practicePrefs.loop;
  // svelte-ignore state_referenced_locally
  practice.setPlayed(practicePrefs.tracks[songId] ?? []);
  // svelte-ignore state_referenced_locally
  practice.setHeard(practicePrefs.heard[songId] ?? []);
  practice.accompany = practicePrefs.accompany;
  // svelte-ignore state_referenced_locally
  const partOf = songId;
  const savedPart = practicePrefs.sections[partOf];
  if (savedPart) practice.setSection(savedPart.from ?? practice.firstNote, savedPart.to ?? practice.duration);
  // Each track can have its own sound: notes Pulsar plays (listen mode, accompaniment) go to their track's,
  // and your keyboard to the sound of the track each key belongs to.
  const trackSounds = new TrackSounds();
  practice.sound = (key, velocity, track) => engine.note(key, velocity, trackSounds.layer(track));
  /** The song's tracks as saved, with the sounds picked here. */
  // svelte-ignore state_referenced_locally
  let tracks = song.tracks.map((t) => ({ ...t }));
  let soundOf = $state(tracks.map((t) => t.sound));
  trackSounds.apply(tracks).then(reportFailed);
  live.practice = practice;
  onDestroy(() => {
    practice.silence();
    trackSounds.release();
    engine.setKeyFilter(null).catch(() => {});
    // The next screen may already have its own practice running.
    if (live.practice === practice) live.practice = null;
    live.look = live.edge = null;
    clearTimeout(partTimer);
    savePart();
  });

  // Mirrors of the practice state, refreshed every frame for the controls.
  let time = $state(practice.time);
  let playing = $state(false);
  let finished = $state(false);
  let hits = $state(0);
  let wrong = $state(0);
  let total = $state(practice.total);
  let speed = $state(1);
  let mode = $state<Mode>("wait");
  let played = $state([...practice.played].sort((a, b) => a - b));
  let heard = $state([...practice.heard].sort((a, b) => a - b));
  /** The track choice on screen: what you play, or when listening, what you hear. */
  const selection = $derived(mode === "listen" ? heard : played);

  // Where to set your keyboard's octave buttons for the tracks you play, and any changes on the way.
  const octaves = $derived(
    planOctaves(
      practice.notes.filter((n) => played.includes(n.track) && n.start >= sectionFrom - 0.001 && n.start < sectionTo),
      practice.bars,
    ),
  );
  const keysFor = (shift: number) => `${noteName(KEYBOARD.low + 12 * shift)}–${noteName(KEYBOARD.high + 12 * shift)}`;
  /** While playing: an octave change coming up in the next few seconds (or just now). */
  const nextChange = $derived(
    octaves.changes.find((c) => c.at - time > -speed && c.at - time < 4 * speed) ?? null,
  );
  let view = $state<SongView>(live.songView);
  let optionsOpen = $state(false);
  let loop = $state(practice.loop);
  let accompany = $state(practice.accompany);
  let muteWrong = $state(practicePrefs.muteWrong);
  // svelte-ignore state_referenced_locally
  const lines = lyricLines(song);
  let showLyrics = $state(practicePrefs.lyrics);

  function setShowLyrics(on: boolean) {
    showLyrics = practicePrefs.lyrics = on;
    savePracticePrefs();
  }
  /** The key filter last sent to the engine ("all" when off), so it's only sent when it changes. */
  let sentFilter = "all";
  let leadIn = $state(practice.leadIn);
  let passes = $state(0);
  let lastScore = $state<number | null>(null);

  // ---- Takes: every full pass, or the part you played before stopping, is recorded and scored; the latest, the best and the ones you keep are saved.
  let takes = $state<Takes>(noTakes());
  let lastTake = $state<Take | null>(null);
  let lastTakeAt = 0;
  /** Which pass the last take was: a pass that jumped around isn't recorded, so it has none. */
  let lastTakePass = $state(-1);
  let reviewing = $state(false);
  /** The record pad was tapped before or during this pass: keep it when it ends. */
  let keepNext = $state(false);

  function saveTakes() {
    songs.saveTakes(songId, $state.snapshot(takes) as Takes).catch(() => {});
  }

  practice.onPass = (recording) => {
    const take: Take = { at: Date.now(), recording, score: review(expectedFor(practice.notes, recording), recording).score };
    const best = addPass(takes, take);
    if (keepNext) keepTake(takes, take);
    lastTake = take;
    lastTakeAt = performance.now();
    lastTakePass = practice.passes;
    lastScore = take.score.overall;
    saveTakes();
    if (keepNext || best) show(keepNext ? "Take kept" : "New best");
    keepNext = false;
    if (!practice.loop && !stopping) reviewing = true;
  };

  /** Stopping part of the way (often to try again) scores what you played, but only the Review button opens it. */
  let stopping = false;
  function stop() {
    stopping = true;
    practice.stop();
    stopping = false;
  }

  // ---- Part of the song: the touch strips (left: start, right: end), the markers above the keyboard, or a
  // right-click on a note set where it starts and ends, always on a note -----------------------------------

  let sectionFrom = $state(practice.from);
  let sectionTo = $state(practice.to);
  let hasSection = $state(practice.hasSection);
  /** The bar of the part's last note (it may ring into the next). */
  const endBar = $derived.by(() => {
    void [sectionFrom, sectionTo, played, heard, mode];
    return barAt(practice.noteStarts[practice.endNote] ?? 0);
  });
  let partTimer: ReturnType<typeof setTimeout>;

  /** Remembers the part of this song you practice, for the next time it's opened. */
  function savePart() {
    const from = practice.from > practice.firstNote + 0.001 ? practice.from : undefined;
    const to = practice.to < practice.duration - 0.001 ? practice.to : undefined;
    const saved = practicePrefs.sections[partOf];
    if (saved?.from === from && saved?.to === to) return;
    if (from === undefined && to === undefined) delete practicePrefs.sections[partOf];
    else practicePrefs.sections[partOf] = { from, to };
    savePracticePrefs();
  }
  /** Left strip: -1 to 1, springing back to 0. Held away from the middle, it moves the start. */
  let jog = 0;
  let jogging = false;
  let lastJogAt = 0;

  /** Bar number (from 1) at song time `t`. */
  const barAt = (t: number) => Math.max(1, practice.bars.filter((b) => b <= t + 1e-3).length);
  /** The notes on screen starting at song time `t`, and their bar: "E5 · bar 12". */
  function noteAt(t: number): string {
    const chord = practice.chords.find((c) => Math.abs(c.start - t) < 0.0005);
    const names = (chord?.notes ?? []).filter((n) => practice.shown.has(n.track)).map((n) => noteName(n.key));
    return [names.slice(0, 3).join(" ") + (names.length > 3 ? "…" : ""), `bar ${barAt(t)}`].filter(Boolean).join(" · ");
  }

  /** Called every frame: while the left strip is held, the start point travels (faster the further it's
   *  pushed); let go and it settles on the nearest note. */
  function updateJog(dt: number, now: number) {
    if (Math.abs(jog) > 0.04 && !reviewing) {
      if (practice.playing) practice.playing = false;
      const from = practice.from + Math.sign(jog) * jog * jog * 10 * dt;
      // Moving the start past the end lets the end go to the end of the song.
      const to = from >= practice.to - 0.05 ? practice.duration : practice.to;
      practice.setSection(from, to);
      show(`Start: bar ${barAt(practice.from)}`);
      jogging = true;
      lastJogAt = now;
    } else if (jogging && now - lastJogAt > 300) {
      jogging = false;
      practice.startOn(practice.from);
      show(`Start: ${noteAt(practice.from)}`);
    }
  }

  function setStart(t: number) {
    live.edge = live.look = null;
    practice.startOn(t);
    show(`Start: ${noteAt(practice.from)}`);
  }

  /** After the end moved: shows it for a moment, then the view is back at the start, ready to play. A song
   *  that's playing carries on undisturbed. */
  function endMoved() {
    show(practice.to >= practice.duration - 0.001 ? "To the end" : `End: ${noteAt(practice.noteStarts[practice.endNote])}`);
    if (practice.playing) return;
    practice.restart();
    live.look = null;
    live.edge = { time: practice.to, at: performance.now() };
  }

  function setEnd(t: number) {
    practice.endOn(t);
    endMoved();
  }

  const endStrip = new StripSteps();
  /** The right strip: note by note, faster the quicker you swipe. */
  function swipeEnd(value: number) {
    const notes = endStrip.move(value, performance.now());
    if (!notes) return;
    practice.moveEnd(notes);
    endMoved();
  }

  /** How long the end stays in view once you've let it be (ms). */
  const EDGE = 1000;
  /** The marker being dragged. */
  let dragging = $state<"start" | "end" | null>(null);
  const markerAt = (t: number) => (t - practice.origin) / (practice.duration - practice.origin || 1);

  function dragMarker(e: PointerEvent) {
    const box = seekBar.getBoundingClientRect();
    const t = practice.origin + ((e.clientX - box.left) / box.width) * (practice.duration - practice.origin);
    if (dragging === "start") setStart(t);
    else if (dragging === "end") setEnd(t);
  }

  /** Arrow keys on a marker: one note at a time. */
  function nudgeMarker(e: KeyboardEvent, which: "start" | "end") {
    const by = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!by) return;
    e.preventDefault();
    if (which === "end") {
      practice.moveEnd(by);
      endMoved();
    } else {
      const starts = practice.noteStarts;
      const i = starts.findIndex((s) => s >= practice.from - 0.001);
      const next = starts[Math.max(0, i + by)];
      if (next !== undefined) setStart(next);
    }
  }

  /** The right-click menu: where it is, and the note it's about. */
  let menu = $state<{ x: number; y: number; time: number } | null>(null);
  let sheetMusic = $state<ReturnType<typeof SheetMusic> | null>(null);

  function contextmenu(e: MouseEvent) {
    const over = e.target as HTMLElement;
    if (reviewing || !(over.tagName === "CANVAS" || over.closest(".sheet-music, .lyrics-layer"))) return;
    const t = view === "sheet" ? sheetMusic?.pick(e.clientX, e.clientY) : live.pick?.(e.clientX, e.clientY);
    const starts = practice.noteStarts;
    if (t === null || t === undefined || !starts.length) return;
    e.preventDefault();
    const time = starts.reduce((best, s) => (Math.abs(s - t) < Math.abs(best - t) ? s : best));
    menu = { x: Math.min(e.clientX, innerWidth - 180), y: Math.min(e.clientY, innerHeight - 170), time };
  }

  function choose(set: (t: number) => void) {
    const time = menu!.time;
    menu = null;
    set(time);
  }

  // ---- Looking around: the wheel scrolls the notes away from where the song is ----------------------------

  /** Seconds of song per pixel of wheel, for the views the stage draws (sheet music scrolls itself). */
  const WHEEL = 0.01;
  /** Scrolled away while the song moves on, the view follows it again after this long (ms). */
  const LOOK_AROUND = 4000;
  let looking = $state(false);

  function wheel(e: WheelEvent) {
    const over = e.target as HTMLElement;
    if (reviewing || view === "sheet" || !(over.tagName === "CANVAS" || over.closest(".lyrics-layer, .corner"))) return;
    const delta = (e.deltaY || e.deltaX) * (e.deltaMode === WheelEvent.DOM_DELTA_LINE ? 32 : 1);
    // Falling notes come from above, so up looks ahead; the tape runs on to the right, so down does.
    const to = (live.look?.to ?? practice.time) + delta * WHEEL * (view === "falling" ? -1 : 1);
    live.look = { to: Math.min(practice.duration, Math.max(practice.startTime, to)), at: performance.now() };
  }

  /** Called every frame: back to following when the song starts, jumps, or has moved on for a while. */
  let was = { time: practice.time, playing: false };
  function updateLook(now: number) {
    const { time, playing } = practice;
    if (live.edge && (playing || (dragging !== "end" && now - live.edge.at > EDGE))) live.edge = null;
    const started = playing && !was.playing;
    const jumped = !playing && !was.playing && time !== was.time;
    const left = playing && !practice.waiting && live.look && now - live.look.at > LOOK_AROUND;
    if (started || jumped || left) live.look = null;
    was = { time, playing };
    looking = live.look !== null;
  }

  function wholeSong() {
    practice.setSection(practice.firstNote, practice.duration);
  }

  function keep(take: Take) {
    if (!keepTake(takes, take)) return;
    saveTakes();
    show("Take kept");
  }

  function forget(take: Take) {
    takes.kept = takes.kept.filter((t) => t.at !== take.at);
    saveTakes();
  }

  let reviewPanel = $state<ReturnType<typeof ReviewPanel> | null>(null);
  const hasTakes = $derived(!!(takes.latest || takes.best || takes.kept.length));

  /** The record pad: keeps the pass you just finished, or else the one you're about to play or playing. */
  function recordPad() {
    const justDone = lastTake && (reviewing || finished || performance.now() - lastTakeAt < 4000);
    if (justDone && !keepNext) return keep(lastTake!);
    if (mode === "listen") return;
    keepNext = !keepNext;
    show(keepNext ? "Keeping this take" : "Not keeping this take");
  }

  function again() {
    reviewing = false;
    practice.restart();
    practice.playing = true;
  }

  onMount(() => {
    songs
      .takes(songId)
      .then((saved) => {
        // A pass that already ended while loading wins over what was saved.
        if (saved && !lastTake) takes = saved;
      })
      .catch(() => {});
    const stopPads = onAction((action) => {
      if (action === "play") {
        // In the review, ▶ (and Space) play the take back; "Play again" there starts practicing.
        if (reviewing) reviewPanel?.togglePlayback();
        else toggle();
      } else if (action === "stop") {
        if (reviewing) reviewing = false;
        else stop();
      } else if (action === "loop") setLoop(!loop);
      else if (action === "record") recordPad();
    });
    // Fader 1: speed, fader 2: lead-in.
    const stopFaders = onFader((fader, value) => {
      if (fader === 1) {
        setSpeed(0.25 + value * 1.25);
        show(`Speed ${Math.round(speed * 100)}%`);
      } else if (fader === 2) {
        setLeadIn(value * 10);
        show(`Lead-in ${leadIn} s`);
      }
    });
    // On this screen the touch strips move through the song instead of bending the sound.
    engine.setStripsAsControls(true).catch(() => {});
    const stopStrips = onStrip((strip, value) => {
      if (strip === "left") jog = value;
      else if (!reviewing) swipeEnd(value);
    });
    let lastFrame = performance.now();
    let raf = requestAnimationFrame(function tick(now) {
      updateJog(Math.min(0.1, (now - lastFrame) / 1000), now);
      updateLook(now);
      lastFrame = now;
      if (practice.from !== sectionFrom || practice.to !== sectionTo) {
        clearTimeout(partTimer);
        partTimer = setTimeout(savePart, 400);
        total = practice.total;
      }
      sectionFrom = practice.from;
      sectionTo = practice.to;
      hasSection = practice.hasSection;
      time = practice.time;
      playing = practice.playing;
      finished = practice.finished;
      hits = practice.hits;
      wrong = practice.wrong;
      passes = practice.passes;
      // Your keyboard plays each coming key in its track's sound.
      trackSounds.setRoute([...practice.played], practice.keyTracks());
      // Wrong keys silent: the engine only lets the keys due now sound.
      const keys = muteWrong ? practice.soundKeys() : null;
      const filter = keys ? keys.join(",") : "all";
      if (filter !== sentFilter) {
        sentFilter = filter;
        engine.setKeyFilter(keys).catch(() => {});
      }
      raf = requestAnimationFrame(tick);
    });
    return () => {
      stopPads();
      stopFaders();
      stopStrips();
      engine.setStripsAsControls(false).catch(() => {});
      cancelAnimationFrame(raf);
    };
  });

  /** A value being adjusted from the keyboard, shown briefly in the corner. */
  let adjusting = $state<string | null>(null);
  let adjustingTimer: ReturnType<typeof setTimeout>;
  function show(text: string) {
    adjusting = text;
    clearTimeout(adjustingTimer);
    adjustingTimer = setTimeout(() => (adjusting = null), 1200);
  }

  function toggle() {
    if (practice.finished) practice.restart();
    practice.playing = !practice.playing;
  }

  /** 25–150%, in 5% steps. */
  function setSpeed(value: number) {
    speed = Math.min(1.5, Math.max(0.25, Math.round(value * 20) / 20));
    practice.setSpeed(speed);
  }

  function setLoop(on: boolean) {
    loop = practice.loop = practicePrefs.loop = on;
    savePracticePrefs();
  }

  /** 0–10 whole seconds. */
  function setLeadIn(value: number) {
    const next = Math.min(10, Math.max(0, Math.round(value)));
    if (next === leadIn) return;
    leadIn = next;
    practice.setLeadIn(leadIn);
    practicePrefs.leadIn = leadIn;
    savePracticePrefs();
  }

  function setMode(m: Mode) {
    mode = m;
    practice.setMode(m);
    total = practice.total;
  }

  function setMuteWrong(on: boolean) {
    muteWrong = practicePrefs.muteWrong = on;
    savePracticePrefs();
  }

  function setAccompany(on: boolean) {
    accompany = practice.accompany = practicePrefs.accompany = on;
    savePracticePrefs();
  }

  function reportFailed(failed: string[]) {
    if (failed.length) showError(`Some tracks play the app's sound: ${failed.join("; ")}`);
  }

  /** Gives a track its own sound (none: the app's), saved with the song. */
  function setTrackSound(track: number, sound: TrackSound | undefined) {
    practice.silence();
    soundOf[track] = sound;
    tracks = tracks.map((t, i) => (i === track ? { name: t.name, ...(sound ? { sound } : {}) } : t));
    songs.save(songId, { ...song, tracks }).catch((e) => showError(String(e)));
    trackSounds.apply(tracks).then(reportFailed);
  }

  /** Tracks with notes; empty ones aren't worth choosing. */
  const playable = practice.tracks.flatMap((t, i) => (t.notes ? [i] : []));
  const playingAny = (tracks: number[]) => tracks.some((t) => playable.includes(t));

  /** Turns a track on or off (to play, or to hear when listening); the last one with notes stays on. */
  function toggleTrack(track: number) {
    const next = selection.includes(track) ? selection.filter((t) => t !== track) : [...selection, track];
    if (!playingAny(next)) return;
    const listening = mode === "listen";
    if (listening) practice.setHeard(next);
    else practice.setPlayed(next);
    const chosen = [...(listening ? practice.heard : practice.played)].sort((a, b) => a - b);
    if (listening) heard = chosen;
    else played = chosen;
    total = practice.total;
    // Remembered per song; every track on is the default, so it isn't stored.
    const prefs = listening ? practicePrefs.heard : practicePrefs.tracks;
    if (chosen.length === practice.tracks.length) delete prefs[songId];
    else prefs[songId] = chosen;
    savePracticePrefs();
  }

  /** What the Sheet music button goes back to. */
  let otherView: SongView = live.songView === "sheet" ? "falling" : live.songView;

  function setView(v: SongView) {
    if (v !== "sheet") otherView = v;
    view = v;
    live.songView = v;
    live.look = null;
  }

  // Seeking: drag along the keyboard's top edge, where the progress light runs.
  let seekBar: HTMLDivElement;
  function seekTo(e: PointerEvent) {
    const box = seekBar.getBoundingClientRect();
    const f = Math.min(1, Math.max(0, (e.clientX - box.left) / box.width));
    practice.seek(practice.origin + f * (practice.duration - practice.origin));
    live.look = null;
  }

  function keydown(e: KeyboardEvent) {
    if (reviewing || (e.target as HTMLElement).closest?.("input, textarea")) return;
    if (e.key === "Enter") toggle();
    else if (e.key === "Home") practice.restart();
  }

  // Capture phase, so Escape closes the menu instead of leaving the song.
  function keydownFirst(e: KeyboardEvent) {
    if (!menu || e.key !== "Escape") return;
    e.stopPropagation();
    menu = null;
  }

  const accuracy = $derived(total ? Math.round((hits / total) * 100) : 0);
  const progress = $derived(
    Math.round(((time - practice.origin) / (practice.duration - practice.origin || 1)) * 100),
  );
</script>

<svelte:window onkeydown={keydown} onkeydowncapture={keydownFirst} onwheel={wheel} oncontextmenu={contextmenu} />

<div class="top">
  <TopBar back={nav.backLabel} onback={() => nav.back()} title={song.title} subtitle={song.artist || undefined}>
    {#snippet actions()}
      {#if hasTakes}
        <button class="options takes" aria-pressed={reviewing} onclick={() => (reviewing = !reviewing)}>
          <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
            <circle cx="12" cy="12" r="8" /><circle class="fill" cx="12" cy="12" r="3.5" />
          </svg>
          Takes
        </button>
      {/if}
      <button
        class="options"
        class:active={view === "sheet"}
        aria-pressed={view === "sheet"}
        onclick={() => setView(view === "sheet" ? otherView : "sheet")}
      >
        <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
          <path d="M9 18V6l10-2v12" /><circle class="fill" cx="6.5" cy="18" r="2.8" /><circle class="fill" cx="16.5" cy="16" r="2.8" />
        </svg>
        Sheet music
      </button>
      <div class="anchor">
        <button class="options" aria-expanded={optionsOpen} onclick={() => (optionsOpen = !optionsOpen)}>
          <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
            <path d="M4 7h10M18 7h2M4 17h4M12 17h8" /><circle cx="16" cy="7" r="2" /><circle cx="10" cy="17" r="2" />
          </svg>
          Options
        </button>
        <Sheet label="Practice options" open={optionsOpen} onclose={() => (optionsOpen = false)} width={300}>
          <div class="sheet">
            <div class="field">
              <span class="label">Mode</span>
              <Segmented
                label="Practice mode"
                value={mode}
                onchange={setMode}
                options={[
                  { value: "wait", label: "Wait for me" },
                  { value: "tempo", label: "Keep tempo" },
                  { value: "listen", label: "Listen" },
                ]}
              />
              {#if mode === "listen"}
                <span class="hint dim">Pulsar plays the song for you</span>
              {/if}
            </div>
            {#if playable.length > 1}
              {@const label = mode === "listen" ? "Tracks to hear" : "Tracks you play"}
              <div class="field">
                <span class="label">{label}</span>
                <div class="tracks" role="group" aria-label={label}>
                  {#each playable as i (i)}
                    {@const track = practice.tracks[i]}
                    {@const on = selection.includes(i)}
                    {@const last = on && !playingAny(selection.filter((t) => t !== i))}
                    <button
                      class="track"
                      class:on
                      aria-pressed={on}
                      disabled={last}
                      title={last ? "At least one track stays on" : undefined}
                      onclick={() => toggleTrack(i)}
                    >
                      <span class="swatch" style:--color={trackCss(i)} aria-hidden="true"></span>
                      <span class="name">{track.name}</span>
                      <span class="count dim">{track.notes}</span>
                    </button>
                  {/each}
                </div>
              </div>
              {#if mode !== "listen" && playable.some((t) => !played.includes(t))}
                <div class="field">
                  <span class="label">The tracks you don't play</span>
                  <Segmented
                    label="The tracks you don't play"
                    value={accompany ? "play" : "show"}
                    onchange={(v) => setAccompany(v === "play")}
                    options={[
                      { value: "show", label: "Leave them out" },
                      { value: "play", label: "Pulsar plays them" },
                    ]}
                  />
                </div>
              {/if}
            {/if}
            <div class="field">
              <span class="label">Sounds</span>
              <div class="sounds">
                {#each playable as i (i)}
                  <SoundPicker
                    name={practice.tracks[i].name}
                    color={trackCss(i)}
                    value={soundOf[i]}
                    onchange={(s) => setTrackSound(i, s)}
                  />
                {/each}
              </div>
            </div>
            {#if lines.length}
              <div class="field">
                <span class="label">Lyrics</span>
                <Segmented
                  label="Lyrics"
                  value={showLyrics ? "show" : "hide"}
                  onchange={(v) => setShowLyrics(v === "show")}
                  options={[
                    { value: "show", label: "Show" },
                    { value: "hide", label: "Hide" },
                  ]}
                />
              </div>
            {/if}
            <div class="field">
              <span class="label">Part of the song</span>
              <span class="plan">
                {#if hasSection}
                  Bars <b>{barAt(sectionFrom)}–{endBar}</b>
                  <button class="edit inline" onclick={wholeSong}>Whole song</button>
                {:else}
                  The whole song
                {/if}
                <br /><span class="dim">Left strip moves the start, right strip the end, note by note. Or drag the markers above the keys, or
                  right-click a note.</span>
              </span>
            </div>
            {#if mode !== "listen"}
              <div class="field">
                <span class="label">Your keyboard</span>
                <span class="plan">
                  Start at <b>{octaveLabel(octaves.shift)}</b> <span class="dim">({keysFor(octaves.shift)})</span>
                  {#each octaves.changes as change (change.at)}
                    <br />then <b>{octaveLabel(change.shift)}</b> at bar {change.bar}
                  {/each}
                  {#if octaves.outside}
                    <br /><span class="dim">
                      {octaves.outside} note{octaves.outside === 1 ? "" : "s"} still off your keys
                    </span>
                  {/if}
                </span>
              </div>
              <div class="field">
                <span class="label">Wrong keys <span class="dim">(on your keyboard)</span></span>
                <Segmented
                  label="Wrong keys"
                  value={muteWrong ? "silent" : "sound"}
                  onchange={(v) => setMuteWrong(v === "silent")}
                  options={[
                    { value: "sound", label: "Make a sound" },
                    { value: "silent", label: "Silent" },
                  ]}
                />
              </div>
            {/if}
            <div class="field">
              <span class="label">Show</span>
              <Segmented
                label="View"
                value={view}
                onchange={setView}
                options={[
                  { value: "falling", label: "Falling" },
                  { value: "tape", label: "Names" },
                  { value: "sheet", label: "Sheet music" },
                ]}
              />
            </div>
            {#if view === "sheet"}
              <div class="field">
                <span class="label">Note names <span class="dim">(on the sheet music)</span></span>
                <Segmented
                  label="Note names"
                  value={practicePrefs.sheetNames ? "show" : "hide"}
                  onchange={(v) => {
                    practicePrefs.sheetNames = v === "show";
                    savePracticePrefs();
                  }}
                  options={[
                    { value: "show", label: "Show" },
                    { value: "hide", label: "Hide" },
                  ]}
                />
              </div>
            {/if}
            <div class="field">
              <span class="label">Speed <span class="dim">(fader 1)</span></span>
              <div class="stepper" role="group" aria-label="Speed">
                <button onclick={() => setSpeed(speed - 0.05)} aria-label="Slower">−</button>
                <span class="mono">{Math.round(speed * 100)}%</span>
                <button onclick={() => setSpeed(speed + 0.05)} aria-label="Faster">+</button>
              </div>
            </div>
            <div class="field">
              <span class="label">Time before the first note <span class="dim">(fader 2)</span></span>
              <div class="stepper" role="group" aria-label="Lead-in">
                <button onclick={() => setLeadIn(leadIn - 1)} aria-label="Shorter lead-in">−</button>
                <span class="mono">{leadIn} s</span>
                <button onclick={() => setLeadIn(leadIn + 1)} aria-label="Longer lead-in">+</button>
              </div>
            </div>
            <div class="field">
              <span class="label">Loop <span class="dim">(or the loop pad)</span></span>
              <Segmented
                label="Loop"
                value={loop ? "on" : "off"}
                onchange={(v) => setLoop(v === "on")}
                options={[
                  { value: "off", label: "Play once" },
                  { value: "on", label: "Loop" },
                ]}
              />
            </div>
            <button class="edit" onclick={() => openEditor(songId)}>Edit notes</button>
          </div>
        </Sheet>
      </div>
    {/snippet}
  </TopBar>
</div>

{#if view === "sheet" && !reviewing}
  <SheetMusic bind:this={sheetMusic} {practice} {song} {songId} tracks={selection} lyrics={showLyrics && lines.length > 0} names={practicePrefs.sheetNames} />
{/if}

<!-- Sheet music has the words under its notes. -->
{#if lines.length && showLyrics && !reviewing && view !== "sheet"}
  <div class="lyrics-layer" transition:fly={{ y: -8, duration: 260, easing: cubicOut }}>
    <Lyrics {lines} {time} singers={song.singers} />
  </div>
{/if}

<!-- Everything sits in this corner; the middle of the screen is only for the notes. -->
<div class="corner">
  <button class="round" onclick={toggle} aria-label={playing ? "Pause song" : "Play song"}>
    {#if playing}
      <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><path d="M8 5v14M16 5v14" /></svg>
    {:else}
      <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><path class="fill" d="M8 5l11 7-11 7z" /></svg>
    {/if}
  </button>
  {#if looking}
    <button class="chip return" title="Back to where the song is" onclick={() => (live.look = null)}>
      <svg viewBox="0 0 24 24" width="13" height="13" aria-hidden="true"><path d="M9 6L4 11l5 5M4 11h10a5 5 0 0 1 0 10h-3" /></svg>
      Return
    </button>
  {/if}
  {#if finished}
    <span class="chip done">
      Done{mode === "listen" ? "" : ` · ${lastTakePass === passes && lastScore !== null ? lastScore : accuracy}%`}
    </span>
    {#if lastTake}<button class="link" onclick={() => (reviewing = true)}>Review</button>{/if}
    <button class="link" onclick={() => practice.restart()}>Again</button>
  {:else if !playing}
    <span class="paused dim">Space or ▶ pad to {mode === "listen" ? "listen" : "play"}</span>
    {#if time > practice.startTime + 0.01}
      <button class="link" onclick={() => practice.restart()}>Start over</button>
    {:else if lastTake && !loop && mode !== "listen"}
      <span class="chip done">Last · {lastTake.score.overall}%</span>
      <button class="link" onclick={() => (reviewing = true)}>Review</button>
    {/if}
  {/if}
  {#if mode === "listen"}
    <span class="chip listening">Listening</span>
  {:else}
    <span class="chip mono" title="Notes hit / notes to play">
      {hits}/{total}{#if wrong}<span class="wrong">{` · ${wrong}`}</span>{/if}
    </span>
  {/if}
  {#if adjusting}
    <span class="chip mono adjusting">{adjusting}</span>
  {:else if speed !== 1}
    <span class="chip mono">{Math.round(speed * 100)}%</span>
  {/if}
  {#if loop}
    <span class="chip loop" title="Starts over at the end">
      Loop{passes ? ` · pass ${passes + 1}` : ""}{lastScore !== null ? ` · last ${lastScore}%` : ""}
    </span>
    {#if lastTake && !finished}<button class="link" onclick={() => (reviewing = true)}>Review</button>{/if}
  {/if}
  {#if mode !== "listen"}
    {#if !playing && !finished && time <= practice.startTime + 0.01 && (octaves.shift || octaves.changes.length)}
      <span class="chip octave" title="Your keyboard's octave buttons, from its normal {keysFor(0)}">
        Set keyboard to {octaveLabel(octaves.shift)}{octaves.changes.length
          ? ` · ${octaves.changes.length} change${octaves.changes.length > 1 ? "s" : ""} later`
          : ""}
      </span>
    {:else if playing && nextChange}
      <span class="chip octave soon">{octaveLabel(nextChange.shift)} at bar {nextChange.bar}</span>
    {/if}
  {/if}
  {#if hasSection}
    <span class="chip section" title="Left strip moves the start, right strip the end; or right-click a note">
      Bars {barAt(sectionFrom)}–{endBar}
      <button class="clear" aria-label="Practice the whole song" onclick={wholeSong}>×</button>
    </span>
  {/if}
  {#if keepNext}
    <span class="chip keeping" title="Tap the record pad again to undo">
      <span class="rec" aria-hidden="true"></span>Keeping this take
    </span>
  {/if}
</div>

{#if reviewing}
  <div class="review-layer" transition:fly={{ y: 18, duration: 240, easing: cubicOut }}>
    <ReviewPanel
      bind:this={reviewPanel}
      {practice}
      {takes}
      layerOf={(track) => trackSounds.layer(track)}
      current={lastTake}
      onclose={() => (reviewing = false)}
      onagain={again}
      onkeep={keep}
      onforget={forget}
    />
  </div>
{/if}

{#if menu}
  <div
    class="menu-back"
    role="presentation"
    onpointerdown={() => (menu = null)}
    onwheel={() => (menu = null)}
    oncontextmenu={(e) => e.preventDefault()}
  ></div>
  <div class="menu" role="menu" aria-label="Part of the song" style:left="{menu.x}px" style:top="{menu.y}px">
    <span class="about dim">{noteAt(menu.time)}</span>
    <button role="menuitem" onclick={() => choose(setStart)}><i class="dot start"></i>Start here</button>
    <button role="menuitem" onclick={() => choose(setEnd)}><i class="dot end"></i>End here</button>
    {#if hasSection}
      <button role="menuitem" onclick={() => choose(wholeSong)}><i class="dot"></i>Whole song</button>
    {/if}
  </div>
{/if}

<div
  class="seek"
  bind:this={seekBar}
  role="slider"
  tabindex="0"
  aria-label="Song position"
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={progress}
  onpointerdown={(e) => {
    seekBar.setPointerCapture(e.pointerId);
    seekTo(e);
  }}
  onpointermove={(e) => {
    if (e.buttons) seekTo(e);
  }}
  onkeydown={(e) => {
    if (e.key === "ArrowRight") practice.seek(practice.time + 2);
    if (e.key === "ArrowLeft") practice.seek(practice.time - 2);
  }}
></div>

<!-- Where the practiced part starts and ends: drag them, or focus one and use the arrow keys. -->
{#each [["start", sectionFrom], ["end", sectionTo]] as const as [which, at] (which)}
  <div
    class="marker {which}"
    class:set={which === "start" ? at > practice.firstNote + 0.001 : at < practice.duration - 0.001}
    class:dragging={dragging === which}
    class:hidden={playing && dragging !== which}
    style:left="clamp(8px, {markerAt(at) * 100}%, 100% - 8px)"
    role="slider"
    tabindex="0"
    title={which === "start" ? "Drag to set the start" : "Drag to set the end"}
    aria-label={which === "start" ? "Start of the part" : "End of the part"}
    aria-valuemin={0}
    aria-valuemax={100}
    aria-valuenow={Math.round(markerAt(at) * 100)}
    onpointerdown={(e) => {
      if (e.button) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      dragging = which;
    }}
    onpointermove={(e) => {
      if (dragging === which) dragMarker(e);
    }}
    onpointerup={() => (dragging = null)}
    onpointercancel={() => (dragging = null)}
    onkeydown={(e) => nudgeMarker(e, which)}
  ></div>
{/each}

<style>
  svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  svg .fill {
    fill: currentColor;
    stroke: none;
  }
  .dim {
    color: var(--mist);
  }
  button {
    font: inherit;
    cursor: pointer;
    color: var(--snow);
  }
  .top {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    z-index: 2;
  }
  .anchor {
    position: relative;
  }
  .options {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 14px;
    border-radius: 999px;
    border: 1px solid var(--line-strong);
    background: rgba(22, 22, 29, 0.6);
    font-size: 13px;
    font-weight: 500;
  }
  .chip.return {
    display: flex;
    align-items: center;
    gap: 6px;
    border-color: rgba(127, 212, 255, 0.45);
    background: rgba(127, 212, 255, 0.16);
    color: var(--tint);
  }
  .options.active {
    border-color: rgba(127, 212, 255, 0.4);
    color: var(--tint);
  }
  .sheet {
    display: grid;
    gap: 14px;
  }
  .field {
    display: grid;
    gap: 6px;
    justify-items: start;
  }
  .label {
    font-size: 12px;
    color: var(--mist);
  }
  .tracks,
  .sounds {
    display: grid;
    gap: 4px;
    width: 100%;
  }
  .track {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: transparent;
    color: var(--mist);
    font-size: 13px;
    text-align: left;
    transition:
      background 120ms,
      color 120ms;
  }
  .track:hover {
    color: var(--snow);
  }
  .track.on {
    color: var(--snow);
    background: rgba(255, 255, 255, 0.06);
    border-color: var(--line-strong);
  }
  .track:disabled {
    cursor: default;
  }
  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    flex: none;
    background: var(--color);
    opacity: 0.3;
  }
  .track.on .swatch {
    opacity: 1;
    box-shadow: 0 0 8px var(--color);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    font-family: var(--mono);
    font-size: 11px;
  }
  .stepper {
    display: flex;
    align-items: center;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: rgba(255, 255, 255, 0.04);
    font-size: 13px;
  }
  .stepper button {
    width: 34px;
    height: 30px;
    border: 0;
    background: transparent;
    color: var(--mist);
    font-size: 16px;
  }
  .stepper button:hover {
    color: var(--snow);
  }
  .stepper .mono {
    min-width: 5ch;
    text-align: center;
  }
  .edit {
    justify-self: start;
    padding: 8px 14px;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: transparent;
    font-size: 13px;
    font-weight: 500;
  }
  .edit:hover {
    border-color: var(--line-strong);
  }

  .paused {
    font-size: 12px;
  }
  .link {
    font-size: 13px;
    border: 0;
    background: transparent;
    color: var(--mist);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .link:hover {
    color: var(--snow);
  }
  .hint {
    font-size: 12px;
  }
  .done,
  .loop,
  .listening,
  .adjusting {
    color: var(--tint);
    border-color: rgba(127, 212, 255, 0.4);
  }

  .lyrics-layer {
    position: absolute;
    top: 66px;
    left: 32px;
    right: 32px;
    max-width: 920px;
    z-index: 1;
    pointer-events: none;
  }
  .section {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-right: 6px;
    color: rgb(255, 181, 71);
    border-color: rgba(255, 181, 71, 0.45);
  }
  .clear {
    width: 18px;
    height: 18px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.08);
    color: inherit;
    font-size: 13px;
    line-height: 1;
  }
  .edit.inline {
    margin-left: 8px;
    padding: 3px 10px;
    font-size: 12px;
  }
  .takes svg .fill {
    fill: var(--coral);
  }
  .takes[aria-pressed="true"] {
    background: rgba(255, 255, 255, 0.12);
  }
  .plan {
    font-size: 13px;
    line-height: 1.5;
  }
  .plan b {
    font-weight: 600;
    color: var(--tint);
  }
  .octave {
    color: var(--tint);
    border-color: rgba(127, 212, 255, 0.4);
  }
  .octave.soon {
    color: rgb(255, 181, 71);
    border-color: rgba(255, 181, 71, 0.5);
  }
  .keeping {
    display: flex;
    align-items: center;
    gap: 7px;
    border-color: rgba(255, 122, 89, 0.45);
  }
  .rec {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--coral);
    box-shadow: 0 0 8px var(--coral);
  }
  .review-layer {
    position: absolute;
    top: 72px;
    bottom: 58px;
    left: 16px;
    right: 16px;
    max-width: 1100px;
    margin: 0 auto;
    display: grid;
    z-index: 3;
  }
  .corner {
    position: absolute;
    left: 20px;
    bottom: 14px;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .round {
    width: 30px;
    height: 30px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    border: 1px solid var(--line-strong);
    background: rgba(22, 22, 29, 0.7);
  }
  .chip {
    font-size: 12px;
    padding: 6px 12px;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: rgba(22, 22, 29, 0.7);
  }
  .wrong {
    color: var(--coral);
  }
  .seek {
    position: absolute;
    left: 0;
    right: 0;
    bottom: -9px;
    height: 14px;
    cursor: pointer;
    touch-action: none;
  }
  /* A small tab standing on the progress light, leaning into the part it bounds. */
  .marker {
    position: absolute;
    bottom: 0;
    width: 10px;
    height: 13px;
    margin-left: -5px;
    border-radius: 2px 7px 2px 2px;
    background: rgba(197, 236, 255, 0.35);
    cursor: ew-resize;
    touch-action: none;
    transition:
      background 120ms,
      opacity 200ms,
      visibility 200ms;
  }
  .marker.hidden {
    opacity: 0;
    visibility: hidden;
  }
  .marker::before {
    content: "";
    position: absolute;
    inset: -8px -7px -4px;
  }
  .marker.end {
    border-radius: 7px 2px 2px 2px;
    background: rgba(255, 181, 71, 0.35);
  }
  .marker.start:is(:hover, .set, .dragging) {
    background: var(--tint);
  }
  .marker.end:is(:hover, .set, .dragging) {
    background: rgb(255, 181, 71);
  }
  .menu-back {
    position: fixed;
    inset: 0;
    z-index: 5;
  }
  .menu {
    position: fixed;
    z-index: 6;
    display: grid;
    min-width: 160px;
    padding: 6px;
    border-radius: 14px;
    border: 1px solid var(--line-strong);
    background: rgba(22, 22, 29, 0.96);
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5);
    font-size: 13px;
  }
  .menu .about {
    padding: 5px 10px 6px;
    font-size: 12px;
  }
  .menu button {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 10px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    text-align: left;
  }
  .menu button:is(:hover, :focus-visible) {
    background: rgba(255, 255, 255, 0.08);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--mist);
  }
  .dot.start {
    background: var(--tint);
  }
  .dot.end {
    background: rgb(255, 181, 71);
  }
  .seek:focus-visible {
    outline-offset: -2px;
  }
</style>
