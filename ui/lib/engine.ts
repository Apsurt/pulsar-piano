// Typed bridge to the Rust side. Sound never goes through here: only control and visuals.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { TrackSound } from "./songs";

export type InstrumentInfo = { id: string; name: string; kind: "soundfont" | "builtin" | "plugin" };
export type MidiDevice = { name: string; connected: boolean };
export type Status = {
  output_device: string;
  sample_rate: number;
  latency_ms: number;
  volume_db: number;
  devices: MidiDevice[];
  instrument: InstrumentInfo | null;
  sounds_dir: string;
  touch: Touch;
};
/** How keyboard velocity maps to loudness. */
export type Touch = "light" | "normal" | "heavy" | "fixed";
export type InstrumentState = {
  state: "loading" | "ready" | "failed";
  instrument: InstrumentInfo;
  error: string | null;
};
/** `device`: played on a MIDI device rather than on screen / computer keys. */
export type Note = { key: number; velocity: number; device: boolean };
/** Per track, the engine layer playing it (0: the app's sound); and sounds that failed to load, and why. */
export type TrackLayers = { layers: number[]; failed: string[] };
/** One of a plugin's own sounds. `id` is what a track stores: `<collection>/<folders>/<name>`; the collection is
 *  "User", "Factory" or another the plugin has. */
export type Patch = { id: string; name: string; category: string; collection: string };
/** Pulsar's ids for Surge XT and Serum 2, the plugins whose own sounds can be picked here. */
export const SURGE_ID = "clap:org.surge-synth-team.surge-xt";
export const SERUM_ID = "vst3:56534558667350736572756D20320000";
/** For each plugin whose sounds can be picked: what to call it, and what it calls its sounds. */
export const PATCH_PLUGINS: Record<string, { name: string; noun: string; plural: string }> = {
  [SURGE_ID]: { name: "Surge", noun: "patch", plural: "patches" },
  [SERUM_ID]: { name: "Serum", noun: "preset", plural: "presets" },
};

const on = <T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> =>
  listen<T>(event, (e) => cb(e.payload));

export const engine = {
  status: () => invoke<Status>("status"),
  instruments: () => invoke<InstrumentInfo[]>("instruments"),
  /** Looks for installed plugins again (one installed since Pulsar started, say); then lists every instrument. */
  rescanPlugins: () => invoke<InstrumentInfo[]>("rescan_plugins"),
  /** Whether Pulsar is looking for plugins right now, as it does after starting. */
  scanningPlugins: () => invoke<boolean>("scanning_plugins"),
  load: (id: string) => invoke<InstrumentInfo>("load_instrument", { id }),
  /** velocity 0 releases the key. With a `layer` (a track's, from setTrackSounds) it plays in that sound;
   *  without, wherever the key is routed, like the keyboard. */
  note: (key: number, velocity: number, layer?: number) => invoke("note", { key, velocity, layer: layer ?? null }),
  /** Loads each track's sound (null: the app's) and says which engine layer plays each track. */
  setTrackSounds: (sounds: (TrackSound | null)[]) => invoke<TrackLayers>("set_track_sounds", { sounds }),
  /** Where keyboard playing goes: presses of these keys to their layer, every other key to `rest`. */
  setRoute: (rest: number, keys: [key: number, layer: number][]) => invoke("set_route", { rest, keys }),
  /** A plugin's own sounds (none for a plugin not in PATCH_PLUGINS), read from its folders now. */
  patches: (instrument: string) => invoke<Patch[]>("patches", { instrument }),
  pedal: (down: boolean) => invoke("pedal", { down }),
  setVolume: (db: number) => invoke("set_volume", { db }),
  setTouch: (touch: Touch) => invoke("set_touch", { touch }),
  /** Only these keyboard keys make sound (null: all). Presses of other keys are still reported. */
  setKeyFilter: (keys: number[] | null) => invoke("set_key_filter", { keys }),
  /** On: the keyboard's pitch bend and mod wheel (touch strips) only come here, they don't change the sound. */
  setStripsAsControls: (on: boolean) => invoke("set_strips_as_controls", { on }),
  /** Downloads a real piano (37 MB) into the sounds folder; gives its instrument id. */
  downloadPiano: () => invoke<string>("download_piano"),
  openSoundsFolder: () => invoke("open_sounds_folder"),
  /** Opens the current plugin's own editor in its own window. */
  openPluginEditor: () => invoke("open_plugin_editor"),
  checkUpdate: () => invoke<string | null>("check_update"),
  installUpdate: () => invoke("install_update"),

  onNote: (cb: (note: Note) => void) => on("note", cb),
  onPedal: (cb: (down: boolean) => void) => on("pedal", cb),
  onDevices: (cb: (devices: MidiDevice[]) => void) => on("devices", cb),
  onInstrument: (cb: (state: InstrumentState) => void) => on("instrument", cb),
  /** The list of instruments changed (the plugins installed here have been found). */
  onInstruments: (cb: () => void) => on("instruments", cb),
  /** How much of the piano has arrived, 0 to 1. */
  onPiano: (cb: (progress: number) => void) => on("piano", cb),
  /** Pulsar started (true) or finished looking for plugins. */
  onScanning: (cb: (scanning: boolean) => void) => on("scanning", cb),
  /** CCs to act on: transport pads ("control" port) and faders/knobs ("keyboard" port). */
  onControl: (cb: (control: { controller: number; value: number; port: "control" | "keyboard" }) => void) =>
    on("control", cb),
  /** The keyboard's pitch bend: -1 (down) to 1 (up), 0 at rest. */
  onBend: (cb: (amount: number) => void) => on("bend", cb),
};
