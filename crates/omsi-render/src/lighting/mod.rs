//! The scene's light worked out on the CPU each frame: the point lights and their grid,

mod lightning;
mod lights;
mod placed_light;

pub(crate) use lightning::*;
pub use lights::*;
