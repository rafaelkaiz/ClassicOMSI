//! What the drivers at the wheel of the timetable buses read of their bus, taken into the
//! [`FrameSnapshot`] at the view sync: where the bus stands, so
//! that the figures (the view's, `omsi_scene::driver`) are placed without reading the simulation.

use super::*;
use glam::{DVec3, Mat4};

/// A timetable bus near the viewer, as its driver reads it (see the module).
pub struct DriverFrame {
    /// The traffic's id of the bus.
    pub id: u64,
    pub ty: Arc<VehicleType>,
    pub position: DVec3,
    /// The body's rotation (heading, pitch and roll).
    pub rotation: Mat4,
}

/// The drivers' part of a [`FrameSnapshot`].
#[derive(Default)]
pub(super) struct Drivers {
    /// Where the viewer is (none: no drivers are posed).
    eye: Option<DVec3>,
    buses: Vec<DriverFrame>,
}

impl FrameSnapshot {
    /// Where the viewer was when the drivers were taken (`TrafficSim::snapshot_drivers`).
    pub fn drivers_eye(&self) -> Option<DVec3> {
        self.drivers.eye
    }

    /// The timetable buses near the viewer, in the traffic's order.
    pub fn driver_buses(&self) -> &[DriverFrame] {
        &self.drivers.buses
    }
}

impl crate::ai_traffic::TrafficSim {
    /// The timetable buses within `within` m of the viewer as their drivers read them, into
    /// `out` (its earlier ones dropped). Nothing when there is no viewer.
    pub fn snapshot_drivers(&self, out: &mut FrameSnapshot, within: f64) {
        let d = &mut out.drivers;
        d.buses.clear();
        d.eye = self.viewer.map(|v| v.pos);
        let Some(eye) = d.eye else { return };
        for c in &self.cars {
            let bus = c.is_bus() || self.omsi_bus_wanted(c.id).is_some();
            if !bus || c.gone || (c.vehicle.position - eye).length() > within {
                continue;
            }
            let v = &c.vehicle;
            d.buses.push(DriverFrame {
                id: c.id,
                ty: v.ty.clone(),
                position: v.position,
                rotation: v.body_rotation(),
            });
        }
    }
}
