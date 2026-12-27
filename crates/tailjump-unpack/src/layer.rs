/*
 * @file layer.rs
 * @brief How deep a piece of code is in the unpacking, and what is known of each depth.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief How deep a piece of code is in the unpacking, and what is known of each depth.

use alloc::vec::Vec;
use core::fmt;

/// @brief How deep code is.
///
/// What was in the image of the file is in layer 0. What code of a layer writes
/// is in the next one, whoever wrote there before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Layer(pub(crate) u8);

impl Layer {
    /// @brief The image of the file.
    pub const IMAGE: Self = Self(0);

    /// @brief The deepest layer that can be told apart.
    pub const DEEPEST: u8 = 62;

    /// @brief Gives the number.
    ///
    /// @return The number, 0 for the image.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }
}

impl fmt::Display for Layer {
    /// @brief Writes the number.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// @brief Pages in a row with bytes of a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayerRegion {
    /// @brief Address of the first byte of the layer.
    pub start: u64,
    /// @brief Address after the last one.
    pub end: u64,
    /// @brief How many bytes between the two are of the layer.
    pub bytes: u64,
    /// @brief How many of them were executed.
    pub executed: u64,
}

/// @brief What is known of a layer whose code was executed. The code that wrote
/// it is that of the layer before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerSummary {
    /// @brief The layer.
    pub layer: Layer,
    /// @brief Bytes that the layer before wrote, data included, counted each
    /// time that they were written.
    pub written: u64,
    /// @brief Bytes of the layer that were executed, counted again if they were
    /// written again. It is 0 for the image, where they are not counted.
    pub executed: u64,
    /// @brief How many times something was written in the layer and then
    /// executed. More than one means that the code came in pieces. It is 0 for
    /// the image.
    pub frames: u32,
    /// @brief Where the bytes of the layer are at the end, in order, as far as
    /// they were not written again by other code. There are 64 at most.
    pub regions: Vec<LayerRegion>,
}

/// @brief That execution went from a layer to another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Transition {
    /// @brief The layer that it left.
    pub from: Layer,
    /// @brief The layer that it went to.
    pub to: Layer,
    /// @brief How many times.
    pub count: u64,
    /// @brief Where it went the first time.
    pub first: u64,
}
