//! Image to character.
//!
//! - [`labels`]: what the picture reader reports (options, choices, key
//!   points, picture parts), shared by the training data, the reader and the
//!   importer so they can't disagree;
//! - [`posing`] and [`picture`]: characters in random poses, seen from any
//!   side, drawn with the exact answers known;
//! - [`sample`]: random characters to learn from;
//! - `reader` (feature `onnx`): runs the trained reader, `pose_model` ones the
//!   user downloaded; [`reading`] is what they
//!   find, which can also be made or corrected by hand;
//! - [`fit`]: adjusts a character until it lines up with the picture;
//! - [`import`]: puts it all together.
//!
//! Everyone drawn here is dressed, and privates are never on, read or set.

pub mod fit;
pub mod import;
pub mod labels;
pub mod picture;
pub mod posing;
#[cfg(feature = "onnx")]
pub mod pose_model;
#[cfg(feature = "onnx")]
pub mod reader;
pub mod reading;
pub mod sample;
