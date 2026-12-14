//! The cab's steering wheel and the player's own: the stock model.cfg turns it with an
//! `anim_rot` on the steered axle's angle (`Axle_Steering_0_L`, radians) times a factor the
//! modder chose - 1450 on the SD200, 1680 on the SD202 and most add-on buses, 922 to 1680
//! elsewhere - so its rotation lock to lock differs from bus to bus. With the setting
//! `cab_wheel_sync` it follows a physical wheel degree for degree instead.

#[cfg(test)]
mod tracking_tests;

use super::VehicleInstance;
use omsi_model::{AnimKind, Animation};

/// The smallest factor (magnitude) of an `anim_rot` on `Axle_Steering_*` taken for a steering
/// wheel: a road wheel turns by the angle itself (57.3, radians to degrees), a steering
/// wheel by 15 to 30 times that (922 to 1680 in the add-ons seen).
pub const CAB_WHEEL_MIN_FACTOR: f32 = 300.0;

/// Whether `a` turns a steering wheel: a rotation on an axle's steering angle by a large
/// factor.
pub fn is_cab_wheel_anim(a: &Animation) -> bool {
    a.kind == Some(AnimKind::Rot)
        && a.factor.abs() >= CAB_WHEEL_MIN_FACTOR
        && a.variable
            .trim()
            .to_ascii_lowercase()
            .starts_with("axle_steering")
}

impl VehicleInstance {
    /// Turn the cab wheel degree for degree with the player's own, which turns `range` degrees
    /// lock to lock (None: as the model says).
    pub fn set_cab_wheel_sync(&mut self, range: Option<f32>) {
        self.cab_wheel_sync = range;
    }

    /// The axle angle (degrees) that stands for half the physical wheel's rotation in the
    /// animations that follow it, and whether every steering wheel's do or only the marked ones.
    pub(super) fn physical_wheel_span(&self) -> (f32, bool) {
        let factor = self
            .animators
            .iter()
            .map(|m| m.cab_wheel_factor())
            .fold(0.0, f32::max);
        match self.cab_wheel_sync {
            Some(range) if factor > 0.0 => ((range * 0.5 / factor).to_degrees(), true),
            _ => (self.physics.max_steer_deg, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_large_rotations_on_the_steering_angle_are_a_steering_wheel() {
        let anim = |kind, variable: &str, factor| Animation {
            kind: Some(kind),
            variable: variable.into(),
            factor,
            ..Default::default()
        };
        assert!(is_cab_wheel_anim(&anim(
            AnimKind::Rot,
            "Axle_Steering_0_L",
            1450.0
        )));
        assert!(is_cab_wheel_anim(&anim(
            AnimKind::Rot,
            "axle_steering_0_l",
            -1680.0
        )));
        // a road wheel, a sliding part, another variable
        assert!(!is_cab_wheel_anim(&anim(
            AnimKind::Rot,
            "Axle_Steering_0_L",
            57.29578
        )));
        assert!(!is_cab_wheel_anim(&anim(
            AnimKind::Trans,
            "Axle_Steering_0_L",
            1450.0
        )));
        assert!(!is_cab_wheel_anim(&anim(AnimKind::Rot, "Lenkwinkel", -1.0)));
        assert!(!is_cab_wheel_anim(&anim(
            AnimKind::Rot,
            "ventilator_rot",
            800.0
        )));
    }

    /// A bus whose cab wheel (and the horn button on it) turns with `Axle_Steering_0_L` by
    /// 1450 and whose road wheel turns by the angle itself.
    pub(super) fn bus(marked: bool) -> VehicleInstance {
        let seed = crate::timetable_run::tests::script_test_vehicle("", "Axle_Steering_0_L\n", "");
        let mut ty = (*seed.ty).clone();
        let cfg = "[mesh]\nlenkrad.o3d\n[newanim]\nanim_rot\nAxle_Steering_0_L\n1450\n\n[mesh]\nhupe.o3d\n[newanim]\nanim_rot\nAxle_Steering_0_L\n-1450\n\n[mesh]\nrad.o3d\n[newanim]\nanim_rot\nAxle_Steering_0_L\n57.29578\n";
        let cfg = if marked {
            cfg.replacen("1450\n", "1450\nopenomsi_cab_wheel\n", 1)
        } else {
            cfg.to_owned()
        };
        ty.model = omsi_model::Model::parse(&omsi_cfg::CfgFile::from_str("model.cfg", &cfg));
        ty.meshes = (0..ty.model.meshes.len())
            .map(|def_index| super::super::VehicleMesh {
                def_index,
                data: Default::default(),
                file: Default::default(),
                stamp: 0,
                materials: Vec::new(),
                overrides: Vec::new(),
                pivot: glam::Mat4::IDENTITY,
                viewpoint: 0,
                skin: Vec::new(),
                keep_winding: false,
            })
            .collect();
        VehicleInstance::new(
            std::sync::Arc::new(ty),
            crate::host::VehicleHost::new(Default::default()),
        )
    }
}
