//! Cached pre-blurred backdrop textures for art-backed surfaces. Native never draws a live blur.

mod cache;
pub mod scrim;

pub use cache::{
    BackdropCache, BackdropKey, BackdropLookup, BackdropState, BackdropTexture,
    DEFAULT_BACKDROP_CAPACITY,
};
