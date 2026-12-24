//! Where a car goes across the road: the one owner of its lateral target. Every sideways
//! wish of a car - the lane its route moves over to, a turn lane, its lane closing ahead to
//! its kind of vehicle, overtaking and keeping to its side, going round something standing
//! (on the lane beside or on the other half of the road), swerving round a car at the kerb,
//! parking and pulling out of a space - is weighed here once a step, in one order, and only
//! what is decided here moves the car sideways. Before, half a dozen planners each set the
//! target at their own point of the step, and whichever ran last won: a car could start an
//! overtake in the step its route wanted the other lane, or two cars moved into the same gap
//! of a lane in the same step, each unaware of the other.
//!
//! The order, most urgent first: what is under way goes on (a lane change runs its course,
//! a pass round something standing is finished or given up, a parking or a pull-out out of
//! a space goes on); a timetable bus's place at its stop is its service's
//! (`bus_service`); making way for an emergency vehicle (`emergency::emergency_way`); the
//! change the car's way requires; an emergency vehicle's corridor (`emergency_corridor`); a
//! bus queueing for its own stop stays where it is; a change of the driver's own choosing;
//! going round something that stands in the way; and else the middle of the lane, or a
//! swerve round a car at the kerb.

use super::*;

/// A car waiting for a gap to make the change its way requires stands this far short of
/// where it must have moved over (m): a move from a standstill is 12 m long
/// (`AiState::start_change`), and one that is not over where the car's own way ends
/// finishes with a jump sideways.
pub const CHANGE_ROOM: f32 = 13.0;

impl TrafficSim {}
