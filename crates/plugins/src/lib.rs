//! CLAP instrument plugins (Surge XT and the like) as Pulsar instruments.
//!
//! Everything about a plugin except its audio lives on the main thread, in a [`PluginHost`]: loading it, its
//! own editor, saving and restoring its sound. Its audio processor goes to the audio thread as a
//! [`PluginInstrument`] and, when the engine swaps it out, is handed back to be shut down properly.

mod host;
mod instrument;
mod patches;
mod scan;
mod serum;
mod surge;
mod vst3;

pub use host::{GuiRequest, ParentWindow, PluginHost, Waker};
pub use instrument::PluginInstrument;
pub use patches::{Patch, patch_state, patches};
pub use scan::{Format, ID_PREFIX, PluginInfo, is_plugin_id, scan};
pub use serum::SERUM_ID;
pub use surge::SURGE_ID;
pub use vst3::{VST3_PREFIX, Vst3Instrument};
