//! Atlas: a map drawn like an engraving, that finds a street and the way there
//! without a network. Everything but the screen and the storage is here.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod atlas;
pub mod canvas;
pub mod country;
pub mod draw;
pub mod font;
mod font_data;
pub mod format;
pub mod geo;
pub mod gpx;
pub mod hours;
mod keepup;
pub mod label;
pub mod look;
pub mod map;
pub mod maps;
pub mod near;
mod nearby;
pub mod pace;
mod pages;
mod rides;
pub mod route;
pub mod saved;
pub mod say;
pub mod search;
pub mod shelf;
pub mod signs;
pub mod steps;
pub mod stream;
pub mod times;
pub mod trip;
mod trips;
pub mod view;
