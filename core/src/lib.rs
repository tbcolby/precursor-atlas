//! Atlas: a map drawn like an engraving, that finds a street and the way there
//! without a network. Everything but the screen and the storage is here.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod canvas;
pub mod draw;
pub mod font;
mod font_data;
pub mod format;
pub mod label;
pub mod map;
pub mod signs;
pub mod view;
