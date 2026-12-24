// Verbatim Awra component for builds pinned before its publication.
// Replace with awra::WaveRange when the next framework revision is published.
use awra::{gdk, prelude, sig, Box, DrawingArea, Label, Orientation, Slider, StyleManager, Widget};
mod wave_range;
pub use wave_range::WaveRange;
