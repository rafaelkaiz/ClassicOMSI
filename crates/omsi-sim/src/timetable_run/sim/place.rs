//! Where a due departure's bus is: the step of its route it is on now, and the part of the
//! route around it that the loaded tiles have, with the trip's stops placed on it.

use super::*;

impl ScheduleSim {}

/// The part of the route a departure's bus is put on, with its stops (`ScheduleSim::route_section`).
pub struct Placing {
    pub trip_name: String,
    pub stations: Vec<i64>,
    pub departure: f64,
    pub leave: Vec<f64>,
    pub steps: Vec<Step>,
    pub station_steps: Vec<Option<usize>>,
    pub slots: Vec<Slot>,
    pub leg: usize,
    pub frac: f64,
    pub at: usize,
    pub start: usize,
    pub end: usize,
    pub section: Vec<usize>,
    pub start_index: usize,
    pub s: f32,
    pub stops: Vec<(usize, f32, f32, f64, i64, f32)>,
    pub served: Vec<bool>,
}
