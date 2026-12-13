//! What a driver figure reads of the vehicle it sits in: the player's bus is read in place,
//! a timetable bus through its copy in the traffic's snapshot (`DriverFrame`), so that the
//! traffic's simulation is not read while its drivers are posed.

use glam::{DVec3, Mat4};
use omsi_sim::view_events::DriverFrame;
use omsi_sim::{VehicleInstance, VehicleType};

/// The vehicle a [`super::DriverFigure`] sits in.
pub trait DriverCar {
    fn ty(&self) -> &VehicleType;
    fn position(&self) -> DVec3;
    /// The body's rotation (heading, pitch and roll).
    fn body_rotation(&self) -> Mat4;
    /// The driver's seat: the vehicle's first `[drivpos]`.
    fn driver_seat(&self) -> Option<omsi_vehicle::cabin::PassPos> {
        super::cabin_of(&self.ty().def)?
            .driver_positions
            .first()
            .cloned()
    }
}

impl DriverCar for VehicleInstance {
    fn ty(&self) -> &VehicleType {
        &self.ty
    }

    fn position(&self) -> DVec3 {
        self.position
    }

    fn body_rotation(&self) -> Mat4 {
        VehicleInstance::body_rotation(self)
    }
}

/// A coupled part with a driver's cab of its own (the NF6D's rear cab), as the driver sitting
/// in it reads it.
pub struct PartCar<'a> {
    pub part: &'a omsi_sim::vehicle::TrailerPart,
    pub main: &'a VehicleInstance,
}

impl DriverCar for PartCar<'_> {
    fn ty(&self) -> &VehicleType {
        &self.part.ty
    }

    fn position(&self) -> DVec3 {
        self.part.position
    }

    fn body_rotation(&self) -> Mat4 {
        self.part.body_rotation()
    }

    /// The cab's seat as [`super::part_cab_seat`] finds it (the NF6D's rear cab car has no
    /// cabin of its own: the seat of its section's stand-in, where its cab is).
    fn driver_seat(&self) -> Option<omsi_vehicle::cabin::PassPos> {
        let k = self
            .main
            .trailers
            .iter()
            .position(|t| std::ptr::eq(t, self.part))?;
        super::part_cab_seat(self.main, k)
    }
}

/// A timetable bus of the traffic's snapshot, as its driver reads it.
pub struct SnapshotBus<'a> {
    pub bus: &'a DriverFrame,
}

impl DriverCar for SnapshotBus<'_> {
    fn ty(&self) -> &VehicleType {
        &self.bus.ty
    }

    fn position(&self) -> DVec3 {
        self.bus.position
    }

    fn body_rotation(&self) -> Mat4 {
        self.bus.rotation
    }
}
