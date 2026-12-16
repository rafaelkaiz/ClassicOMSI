//! Humans (`.hum`): skinned models posed by OMSI 2's own animation (`crate::human_omsi`). The
//! rig is measured from the `[links]` joints and the mesh; bones are addressed by the engine ids
//! given by `[setbone]` (-2 … -14): thighs, shins, upper arms, forearms, hip, torso, head, hands.

use anyhow::{Context, Result};
use glam::{Affine3A, Mat3A, Quat, Vec2, Vec3, Vec3A};
use omsi_content::Human;
use omsi_geometry::{MeshData, mesh_from_o3d};
use omsi_model::Model;
use std::path::{Path, PathBuf};

mod rig;
mod skin;
#[cfg(test)]
mod tests;

pub use rig::{HumanMesh, HumanType, Influence, Joints, Rig};
pub use skin::{curl_hands, grip_centres, hand_slot, skin, skin_from, slots_from_omsi};

/// Engine bone ids of `[setbone]`.
pub const BONE_OS_L: i32 = -2;
pub const BONE_OS_R: i32 = -3;
pub const BONE_US_L: i32 = -4;
pub const BONE_US_R: i32 = -5;
pub const BONE_OA_L: i32 = -6;
pub const BONE_OA_R: i32 = -7;
pub const BONE_UA_L: i32 = -8;
pub const BONE_UA_R: i32 = -9;
pub const BONE_HIP: i32 = -10;
pub const BONE_MAIN: i32 = -11;
pub const BONE_HEAD: i32 = -12;
pub const BONE_HAND_L: i32 = -13;
pub const BONE_HAND_R: i32 = -14;

/// Bone transform slots: the thirteen engine bones (id -2 … -14 → slot 0 … 12), the two
/// feet split off the shins and the toes split off the feet.
pub const SLOTS: usize = 17;
const THIGH: [usize; 2] = [0, 1];
const SHIN: [usize; 2] = [2, 3];
const MAIN: usize = 9;
const HEAD: usize = 10;
const HAND: [usize; 2] = [11, 12];
const FOOT: [usize; 2] = [13, 14];
const TOE: [usize; 2] = [15, 16];
/// Index 0 is the left side, 1 the right; this is the sign of x on that side.
const SIDE: [f32; 2] = [-1.0, 1.0];

/// The transform slot of an engine bone id.
pub fn slot_of(id: i32) -> Option<usize> {
    (BONE_HAND_R..=BONE_OS_L)
        .contains(&id)
        .then(|| (-id - 2) as usize)
}

fn bone_id_by_name(name: &str) -> Option<i32> {
    match name.trim().to_ascii_lowercase().replace('_', "").as_str() {
        "osl" => Some(BONE_OS_L),
        "osr" => Some(BONE_OS_R),
        "usl" => Some(BONE_US_L),
        "usr" => Some(BONE_US_R),
        "oal" => Some(BONE_OA_L),
        "oar" => Some(BONE_OA_R),
        "ual" => Some(BONE_UA_L),
        "uar" => Some(BONE_UA_R),
        "hip" => Some(BONE_HIP),
        "main" => Some(BONE_MAIN),
        "head" => Some(BONE_HEAD),
        "handl" => Some(BONE_HAND_L),
        "handr" => Some(BONE_HAND_R),
        _ => None,
    }
}

/// What a human is doing; drives the pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Activity {
    Stand,
    Walk,
    Sit,
    /// Standing at the cash desk with the right hand held out.
    Pay,
}

/// How much of a run the gait is (0 walking … 1 running), by the speed (m/s).
pub fn run_factor(speed: f32) -> f32 {
    smoothstep(2.0, 3.4, speed)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
