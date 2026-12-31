//! Where an AI vehicle is on the lanes and what it shows.

#[derive(Debug, Clone, Default)]
pub struct AiState {
    /// The vehicle's `[ai_veh_type]` (0 car, 1 taxi, 2 bus, 3 truck; -1 a timetable bus).
    pub veh_type: i32,
    pub lane: usize,
    pub s: f32,
    pub speed: f32,
    pub blinker: i32,
    pub braking: bool,
    /// From the vehicle's origin (the lane position `s`) to its front and rear bumper (m).
    pub front: f32,
    pub rear: f32,
}
