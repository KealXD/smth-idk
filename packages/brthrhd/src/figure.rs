//! Characters in 3D: a player's skin with the cosmetics worn on it, drawn on the processor.
//!
//! Model space is the lobby's: y up from the feet (a player is 32 tall, the neck at 24), the front faces +z and the
//! character's right is -x. The shapes and movements of the cosmetics are those of the mod in the game.

mod lit;
mod math;
mod mesh;
mod picture;
mod plain;
mod plain_skin;
mod preview;
mod stage;

pub use lit::{Camera, LitFigure, Place, Pose};
pub use math::{Mat, Vec3, vec3};
pub use picture::Picture;
pub use plain_skin::plain_skin;
pub use preview::{Preview, View};
pub use stage::{Drawing, Layer, Member, Stage, Tag};

use crate::cosmetics::Selection;

/// What of a selection can be seen
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outfit {
    pub cape: String,
    pub head: String,
    pub back: String,
    pub arms: String,
    pub legs: String,
}

impl From<&Selection> for Outfit {
    fn from(worn: &Selection) -> Self {
        Self {
            cape: worn.cape.clone(),
            head: worn.head.clone(),
            back: worn.back.clone(),
            arms: worn.arms.clone(),
            legs: worn.legs.clone(),
        }
    }
}
