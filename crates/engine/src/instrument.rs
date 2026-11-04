use crate::MidiEvent;

/// A sound source. Every method runs on the audio thread: they must not block, lock or allocate.
pub trait Instrument: Send {
    fn handle(&mut self, event: MidiEvent);
    /// Overwrites `left` and `right` (same length, at most [`MAX_BLOCK`](crate::MAX_BLOCK)) with the next block.
    fn render(&mut self, left: &mut [f32], right: &mut [f32]);
    /// Called once, just before the instrument is swapped out and sent off the audio thread to be dropped.
    fn retire(&mut self) {}
}
