//! Traffic lights (docs/OMSI_TRAFFIC.md part 4): the program, the clock, the paths, the
//! requests, and vehicles at lights on hand-built networks.

use glam::DVec3;
use omsi_cfg::CfgFile;
use omsi_scenery::SceneryObject;

use super::drive_tests::{World, car};
use super::network_tests::{line, object_path};
use super::*;

/// A program of `cycle` seconds; each light is its (phase, duration) list.
pub(super) fn light_program(cycle: f32, lights: &[&[(u8, f32)]]) -> LightProgram {
    LightProgram {
        lights: lights
            .iter()
            .map(|phases| Light {
                name: String::new(),
                phases: phases
                    .iter()
                    .map(|(phase, time)| LightPhase {
                        phase: *phase,
                        time: *time,
                    })
                    .collect(),
                actphase: PHASE_OFF,
                blockingphase: BLOCKING_OPEN,
                anforderung: 0.0,
                anforderung_frame: 0,
                approach_dist: DEFAULT_APPROACH_DIST,
            })
            .collect(),
        stops: Vec::new(),
        cycle,
    }
}

fn stop(light: usize, time: f32, if_anf: bool) -> LightStop {
    LightStop {
        light,
        time,
        jumptime: -1.0,
        if_anf,
    }
}

fn jump(light: usize, time: f32, if_anf: bool, to: f32) -> LightStop {
    LightStop {
        jumptime: to,
        ..stop(light, time, if_anf)
    }
}

/// One running copy of `program`, its clock at 0.
fn running(program: &LightProgram) -> LightGroup {
    let mut lights = Lights::new();
    lights.add_object(0, 1, program);
    lights.tie_lamp(0, 1, Some("0")).unwrap();
    lights.groups.remove(0)
}

/// The clock after `seconds` in frames of 0.1 s, counted from `frame`.
fn run(g: &mut LightGroup, seconds: f32, frame: &mut u32) {
    for _ in 0..(seconds / 0.1).round() as u32 {
        *frame += 1;
        g.calculate(0.1, *frame);
    }
}

const MAIN: &[(u8, f32)] = &[(3, 2.0), (6, 11.0), (9, 3.0), (0, 0.0)];
const SIDE: &[(u8, f32)] = &[(0, 19.0), (3, 2.0), (6, 11.0), (9, 3.0), (0, 0.0)];

/// §4.2
#[test]
fn a_program_is_read_from_the_object_file_with_stops_and_jumps_in_file_order() {
    let sco = SceneryObject::parse(&CfgFile::from_str(
        "objects/x.sco",
        "[traffic_lights_group]\n38\n[traffic_light]\nmain\n[phase]\n3\n2\n[phase]\n6\n11\n\
         [traffic_light]\nside\n[phase]\n0\n19\n[approachdist]\n25\n\
         [traffic_light_jump]\n1\n19\n1\n0\n[traffic_light_stop]\n1\n10\n1\n\
         [traffic_light_stop]\n0\n30\n0\n",
    ));
    let p = LightProgram::from_sco(&sco).unwrap();
    assert_eq!(p.cycle, 38.0);
    assert_eq!(p.lights[0].name, "main");
    let phase = |phase, time| LightPhase { phase, time };
    assert_eq!(p.lights[0].phases, [phase(3, 2.0), phase(6, 11.0)]);
    assert_eq!(
        (p.lights[0].approach_dist, p.lights[1].approach_dist),
        (10.0, 25.0)
    );
    assert_eq!(
        p.stops,
        [
            jump(1, 19.0, true, 0.0),
            stop(1, 10.0, true),
            stop(0, 30.0, false)
        ]
    );
}

/// §4.3
#[test]
fn an_object_without_a_cycle_or_without_lights_gets_no_program() {
    let parse = |text| SceneryObject::parse(&CfgFile::from_str("objects/x.sco", text));
    let no_cycle = parse("[traffic_light]\nmain\n[phase]\n6\n10\n");
    let zero = parse("[traffic_lights_group]\n0\n[traffic_light]\nmain\n[phase]\n6\n10\n");
    let no_light = parse("[traffic_lights_group]\n38\n");
    for sco in [no_cycle, zero, no_light] {
        assert_eq!(LightProgram::from_sco(&sco), None);
    }
}

/// §4.3
#[test]
fn a_placed_junction_starts_dark_and_open_at_clock_0_and_a_stray_stop_gets_light_0() {
    let mut program = light_program(38.0, &[MAIN, SIDE]);
    program.stops = vec![stop(7, 5.0, true)];
    program.lights[0].anforderung = 1.0;
    program.lights[0].actphase = 0.0;
    let mut lights = Lights::new();
    let index = lights.add_object(4, 9, &program);
    let g = &lights.groups[index];
    assert_eq!((g.ampeltime, g.running, g.zyklus), (0.0, false, 38.0));
    assert_eq!(g.stops[0].light, 0);
    for l in &g.lights {
        assert_eq!((l.actphase, l.blockingphase, l.anforderung), (12.0, 3, 0.0));
    }
    assert!(lights.group(4, 9).is_some() && lights.group(4, 8).is_none());
}

/// §4.3
#[test]
fn a_lamp_is_tied_by_its_first_string_variable_and_starts_the_junction() {
    let program = light_program(38.0, &[MAIN, SIDE]);
    let mut lights = Lights::new();
    lights.add_object(0, 1, &program);
    for bad in [
        None,
        Some(""),
        Some("x"),
        Some("1.0"),
        Some("-1"),
        Some("2"),
    ] {
        assert_eq!(lights.tie_lamp(0, 1, bad), None, "{bad:?}");
    }
    assert_eq!(lights.tie_lamp(0, 2, Some("1")), None);
    assert!(!lights.groups[0].running);
    let link = lights.tie_lamp(0, 1, Some(" 1")).unwrap();
    assert_eq!((link.object, link.light), (1, 1));
    assert!(lights.groups[0].running);
}

/// §4.3
#[test]
fn a_lamp_reads_the_phase_and_the_request_of_its_light_and_0_without_one() {
    let program = light_program(38.0, &[MAIN, SIDE]);
    let mut lights = Lights::new();
    lights.add_object(0, 1, &program);
    let main = lights.tie_lamp(0, 1, Some("0"));
    let side = lights.tie_lamp(0, 1, Some("1"));
    let net = {
        let mut net = Network::new();
        net.tile((0, 0));
        net
    };
    lights.calculate(&net, 0.1, 1);
    lights.groups[0].lights[1].anforderung = 1.0;
    lights.groups[0].lights[1].anforderung_frame = 1;
    assert_eq!(
        lights.lamp(main),
        LampVars {
            phase: 3.0,
            approach: 0.0
        }
    );
    assert_eq!(
        lights.lamp(side),
        LampVars {
            phase: 0.0,
            approach: 1.0
        }
    );
    assert_eq!(
        lights.lamp(None),
        LampVars {
            phase: 0.0,
            approach: 0.0
        }
    );
    lights.clear_tile(0);
    assert_eq!(lights.lamp(main), LampVars::default());
}

/// §4.3
#[test]
fn a_junction_without_a_lamp_never_runs() {
    let program = light_program(38.0, &[MAIN, SIDE]);
    let mut lights = Lights::new();
    lights.add_object(0, 1, &program);
    let mut net = Network::new();
    net.tile((0, 0));
    for frame in 1..200 {
        lights.calculate(&net, 0.1, frame);
    }
    let g = &lights.groups[0];
    assert_eq!((g.ampeltime, g.lights[0].actphase), (0.0, 12.0));
    assert_eq!(g.lights[1].blockingphase, 3);
}

/// §4.4
#[test]
fn the_clock_runs_only_on_a_loaded_tile() {
    let program = light_program(38.0, &[MAIN]);
    let mut lights = Lights::new();
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    lights.add_object(tile, 1, &program);
    lights.tie_lamp(tile, 1, Some("0")).unwrap();
    lights.calculate(&net, 0.5, 1);
    net.tiles[tile as usize].loaded = false;
    lights.calculate(&net, 0.5, 2);
    assert_eq!(lights.groups[0].ampeltime, 0.5);
}

/// §4.2, §4.4
#[test]
fn phases_follow_each_other_from_second_0_and_the_last_one_lasts_to_the_end_of_the_cycle() {
    let mut g = running(&light_program(38.0, &[MAIN, SIDE]));
    let mut frame = 0;
    let mut seen = Vec::new();
    for second in [1.0, 5.0, 14.0, 17.0, 20.0, 30.0, 37.0] {
        let left = second - g.ampeltime;
        run(&mut g, left, &mut frame);
        seen.push((g.lights[0].actphase as u8, g.lights[1].actphase as u8));
    }
    assert_eq!(
        seen,
        [(3, 0), (6, 0), (9, 0), (0, 0), (0, 3), (0, 6), (0, 0)]
    );
    assert_eq!(phase_at(&g.lights[0].phases, 2.0), 6);
    assert_eq!(phase_at(&g.lights[0].phases, 1.99), 3);
}

/// §4.4
#[test]
fn the_clock_starts_again_at_0_once_it_is_past_the_cycle() {
    let mut g = running(&light_program(10.0, &[MAIN]));
    g.ampeltime = 9.95;
    g.calculate(0.05, 1);
    assert_eq!(g.ampeltime, 10.0);
    g.calculate(0.05, 2);
    assert_eq!((g.ampeltime, g.lights[0].actphase), (0.0, 3.0));
}

/// §4.4
#[test]
fn phase_numbers_fall_into_bands_of_three() {
    let bands: Vec<u8> = (0..14).map(|p| blocking_phase(p as f32)).collect();
    assert_eq!(bands, [0, 0, 0, 1, 1, 1, 3, 3, 3, 2, 2, 2, 3, 3]);
}

/// §4.4
#[test]
fn a_light_without_phases_keeps_its_state_and_its_request() {
    let mut g = running(&light_program(38.0, &[MAIN, &[]]));
    g.lights[1].anforderung = 1.0;
    let mut frame = 0;
    run(&mut g, 5.0, &mut frame);
    let l = &g.lights[1];
    assert_eq!((l.actphase, l.blockingphase, l.anforderung), (12.0, 3, 1.0));
}

/// §4.4, §4.6
#[test]
fn a_stop_holds_the_clock_just_before_its_time_until_its_light_is_requested() {
    let mut program = light_program(38.0, &[MAIN, SIDE]);
    program.stops = vec![stop(1, 10.0, true)];
    let mut g = running(&program);
    let mut frame = 0;
    run(&mut g, 30.0, &mut frame);
    assert!(g.ampeltime < 10.0 && g.ampeltime > 9.85, "{}", g.ampeltime);
    assert_eq!(g.lights[0].actphase, 6.0);
    assert!(g.stood);
    g.lights[1].anforderung = 1.0;
    g.lights[1].anforderung_frame = frame;
    run(&mut g, 0.2, &mut frame);
    assert!(g.ampeltime > 10.0);
    assert!(!g.stood);
}

/// §4.4, §4.6
#[test]
fn a_stop_for_no_request_holds_the_clock_while_its_light_is_requested() {
    let mut program = light_program(38.0, &[MAIN, SIDE]);
    program.stops = vec![stop(0, 10.0, false)];
    let mut g = running(&program);
    let mut frame = 0;
    for _ in 0..300 {
        frame += 1;
        g.lights[0].anforderung = 1.0;
        g.lights[0].anforderung_frame = frame;
        g.calculate(0.1, frame);
    }
    assert!(g.ampeltime < 10.0);
    run(&mut g, 1.5, &mut frame);
    assert!(g.ampeltime > 10.0);
}

/// §4.4
#[test]
fn a_jump_nobody_asked_for_sets_the_clock_to_its_target() {
    let mut program = light_program(38.0, &[MAIN, SIDE]);
    program.stops = vec![jump(1, 19.0, true, 0.0)];
    let mut g = running(&program);
    let mut frame = 0;
    let mut side = Vec::new();
    for _ in 0..600 {
        run(&mut g, 0.1, &mut frame);
        side.push(g.lights[1].actphase);
    }
    assert!(side.iter().all(|p| *p == 0.0));
    assert!(g.ampeltime < 19.0);
    let mut asked = running(&program);
    asked.lights[1].anforderung = 1.0;
    asked.lights[1].anforderung_frame = 1000;
    let mut frame = 0;
    run(&mut asked, 25.0, &mut frame);
    assert_eq!(asked.lights[1].actphase, 6.0);
}

/// §4.4
#[test]
fn the_first_stop_that_fails_ends_the_scan() {
    let mut program = light_program(38.0, &[MAIN, SIDE]);
    program.stops = vec![stop(1, 10.0, true), jump(0, 10.0, true, 30.0)];
    let mut held = running(&program);
    let mut frame = 0;
    run(&mut held, 20.0, &mut frame);
    assert!(held.ampeltime < 10.0);
    program.stops.reverse();
    let mut jumped = running(&program);
    let mut frame = 0;
    run(&mut jumped, 10.5, &mut frame);
    assert!(jumped.ampeltime > 30.0, "{}", jumped.ampeltime);
}

/// §4.4
#[test]
fn a_request_is_dropped_eight_frames_after_it_was_last_made() {
    let mut g = running(&light_program(38.0, &[MAIN]));
    g.lights[0].anforderung = 1.0;
    g.lights[0].anforderung_frame = 100;
    g.calculate(0.05, 108);
    assert_eq!(g.lights[0].anforderung, 1.0);
    g.calculate(0.05, 109);
    assert_eq!(g.lights[0].anforderung, 0.0);
}

/// A 200 m road north into a junction object at the origin with one 20 m path under light
/// 0, and 300 m of road after it.
struct Junction {
    w: World,
    lights: Lights,
    lead: PathId,
    lit: PathId,
    exit: PathId,
    lamp: Option<LampLink>,
}

fn junction(program: &LightProgram, with_lamp: bool) -> Junction {
    let mut net = Network::new();
    let tile = net.tile((0, 0));
    let lane = [SplinePathSpec {
        typ: TYP_ROAD,
        offset_x: 0.0,
        offset_y: 0.0,
        width: 3.0,
        reverse: 0,
    }];
    let lead = net.add_spline(tile, 1, line(0.0, -210.0, 0.0, 200.0), false, &lane, &[])[0];
    let exit = net.add_spline(tile, 2, line(0.0, 10.0, 0.0, 300.0), false, &lane, &[])[0];
    let mut path = object_path(0.0, -10.0, 0.0, 20.0);
    path.ampel = 0;
    let lit = net.add_object(tile, 3, DVec3::ZERO, 0.0, &[path], &[], Some(program))[0];
    net.post_calc();
    let mut lights = Lights::new();
    lights.add_object(tile, 3, program);
    let lamp = with_lamp.then(|| lights.tie_lamp(tile, 3, Some("0")).unwrap());
    Junction {
        w: World::new(net),
        lights,
        lead,
        lit,
        exit,
        lamp,
    }
}

impl Junction {
    /// Frames of 50 ms in the order of Omsi.exe: the clocks, the vehicles, the paths.
    fn run(
        &mut self,
        all: &mut [Vehicle],
        seconds: f32,
        mut each: impl FnMut(&Junction, &[Vehicle]),
    ) {
        for _ in 0..(seconds / 0.05).round() as u32 {
            self.lights.calculate(&self.w.net, 0.05, self.w.frame);
            step_all(all, &mut self.w.env(0.05));
            self.lights.refresh_blockings(&mut self.w.net, self.w.frame);
            self.w.now += 0.05;
            self.w.frame += 1;
            each(self, all);
        }
    }

    /// From the front of `v` to the start of the lit path, for a vehicle on the lead.
    fn to_line(&self, v: &Vehicle) -> f32 {
        200.0 - (v.info.path_pos.z + v.info.z_f)
    }

    fn clock(&self) -> f32 {
        self.lights.groups[0].ampeltime
    }
}

/// §4.5
#[test]
fn a_lit_path_takes_its_lights_state_each_frame_and_other_paths_are_left_alone() {
    let mut j = junction(&light_program(1000.0, &[&[(0, 1.0)]]), true);
    j.w.net.path_mut(j.lead).unwrap().blockiert = 12;
    let mut seen = Vec::new();
    for blockingphase in [0, 1, 2, 3] {
        j.lights.groups[0].lights[0].blockingphase = blockingphase;
        j.lights.refresh_blockings(&mut j.w.net, 1);
        seen.push(j.w.net.path(j.lit).unwrap().blockiert);
    }
    assert_eq!(seen, [1, 3, 4, 0]);
    assert_eq!(j.w.net.path(j.lead).unwrap().blockiert, 12);
}

/// §4.6
#[test]
fn a_path_that_was_asked_for_hands_the_request_to_its_light() {
    let mut j = junction(&light_program(1000.0, &[&[(0, 1.0)]]), true);
    j.w.net.path_mut(j.lit).unwrap().request = true;
    j.w.net.path_mut(j.lead).unwrap().request = true;
    j.lights.refresh_blockings(&mut j.w.net, 77);
    let l = &j.lights.groups[0].lights[0];
    assert_eq!((l.anforderung, l.anforderung_frame), (1.0, 77));
    assert!(!j.w.net.path(j.lit).unwrap().request);
    assert!(j.w.net.path(j.lead).unwrap().request);
}

/// §4.3, §4.6
#[test]
fn a_path_asks_from_the_approach_distance_of_its_light() {
    let mut program = light_program(1000.0, &[&[(0, 1.0)]]);
    program.lights[0].approach_dist = 40.0;
    let mut j = junction(&program, true);
    let link = j.w.net.path(j.lit).unwrap().light.unwrap();
    assert_eq!((link.index, link.approach_dist), (0, Some(40.0)));
    let mut all = [car(&j.w.net, 8, j.lead, 100.0)];
    let mut first = None;
    j.run(&mut all, 30.0, |j, all| {
        if first.is_none() && j.lights.lamp(j.lamp).approach == 1.0 {
            first = Some(j.to_line(&all[0]));
        }
    });
    let d = first.unwrap();
    assert!(d < 40.0 && d > 30.0, "{d}");
}

/// §4.7
#[test]
fn a_car_stops_before_the_start_of_a_red_path_and_goes_on_green() {
    let mut j = junction(
        &light_program(1000.0, &[&[(0, 30.0), (3, 2.0), (6, 1.0)]]),
        true,
    );
    let mut all = [car(&j.w.net, 8, j.lead, 50.0)];
    j.run(&mut all, 29.0, |_, _| {});
    let d = j.to_line(&all[0]);
    assert_eq!(all[0].info.veloc, 0.0);
    assert!(d > 1.0 && d < 2.0, "{d}");
    j.run(&mut all, 2.9, |_, _| {});
    assert_eq!((all[0].info.veloc, j.lights.lamp(j.lamp).phase), (0.0, 3.0));
    j.run(&mut all, 20.0, |_, _| {});
    assert_eq!(all[0].info.path, j.exit);
}

/// §4.7
#[test]
fn a_car_whose_front_is_past_the_start_when_yellow_comes_drives_on_and_the_next_one_stops() {
    let reach = {
        let mut j = junction(&light_program(1000.0, &[&[(6, 1.0)]]), true);
        let mut all = [car(&j.w.net, 8, j.lead, 50.0)];
        let mut at = None;
        j.run(&mut all, 40.0, |j, all| {
            if at.is_none() && all[0].info.path == j.lead && j.to_line(&all[0]) < 4.0 {
                at = Some(j.clock());
            }
        });
        at.unwrap()
    };
    let mut j = junction(&light_program(1000.0, &[&[(6, reach), (9, 1.0)]]), true);
    let mut all = [
        car(&j.w.net, 8, j.lead, 50.0),
        car(&j.w.net, 9, j.lead, 10.0),
    ];
    let mut slowest = f32::MAX;
    j.run(&mut all, 60.0, |j, all| {
        if j.clock() > reach {
            slowest = slowest.min(all[0].info.veloc);
        }
    });
    assert_eq!(j.w.net.path(j.lit).unwrap().blockiert, 4);
    assert_eq!(all[0].info.path, j.exit);
    assert!(slowest > 0.0);
    let d = j.to_line(&all[1]);
    assert_eq!((all[1].info.path, all[1].info.veloc), (j.lead, 0.0));
    assert!(d > 1.0 && d < 2.0, "{d}");
}

/// §4.6, §4.7
#[test]
fn a_demand_light_changes_only_once_it_is_asked_for_and_the_request_lapses_after_the_car() {
    let mut program = light_program(60.0, &[&[(0, 20.0), (6, 20.0), (0, 1.0)]]);
    program.lights[0].approach_dist = 30.0;
    program.stops = vec![stop(0, 10.0, true)];
    let mut j = junction(&program, true);
    j.run(&mut [], 40.0, |_, _| {});
    assert!(j.clock() < 10.0);
    assert_eq!(j.w.net.path(j.lit).unwrap().blockiert, 1);
    let mut all = [car(&j.w.net, 8, j.lead, 20.0)];
    let (mut asked_at, mut gaps, mut waited) = (None, 0, 0);
    j.run(&mut all, 45.0, |j, all| {
        let asked = j.lights.lamp(j.lamp).approach == 1.0;
        if asked && asked_at.is_none() {
            asked_at = Some(j.to_line(&all[0]));
        }
        if all[0].info.path == j.lead && asked_at.is_some() {
            waited += 1;
            gaps += u32::from(!asked);
        }
    });
    let d = asked_at.unwrap();
    assert!(d < 30.0 && d > 20.0, "{d}");
    assert!(waited > 100 && gaps == 0, "{waited} {gaps}");
    assert_eq!(all[0].info.path, j.exit);
    assert_eq!(j.lights.lamp(j.lamp).approach, 0.0);
    j.run(&mut all, 120.0, |_, _| {});
    assert!(j.clock() < 10.0);
}

/// §4.3, §4.7
#[test]
fn a_junction_without_lamps_stays_open() {
    let mut j = junction(&light_program(1000.0, &[&[(0, 1.0)]]), false);
    let mut all = [car(&j.w.net, 8, j.lead, 50.0)];
    let mut slowest = f32::MAX;
    j.run(&mut all, 40.0, |j, all| {
        slowest = slowest.min(all[0].info.veloc);
        assert_eq!(j.w.net.path(j.lit).unwrap().blockiert, 0);
    });
    assert_eq!(all[0].info.path, j.exit);
    assert!(slowest > 0.0);
}

/// §4.4
#[test]
fn two_junctions_keep_their_own_clocks() {
    let program = light_program(38.0, &[MAIN, SIDE]);
    let mut net = Network::new();
    let (a, b) = (net.tile((0, 0)), net.tile((1, 0)));
    let mut lights = Lights::new();
    lights.add_object(a, 1, &program);
    lights.tie_lamp(a, 1, Some("0")).unwrap();
    let mut frame = 0;
    let mut run = |lights: &mut Lights, seconds: f32| {
        for _ in 0..(seconds / 0.1f32).round() as u32 {
            frame += 1;
            lights.calculate(&net, 0.1, frame);
        }
    };
    run(&mut lights, 7.0);
    lights.add_object(b, 1, &program);
    let lamp_b = lights.tie_lamp(b, 1, Some("0"));
    run(&mut lights, 4.0);
    let clock = |lights: &Lights, tile| lights.group(tile, 1).unwrap().ampeltime;
    assert!((clock(&lights, a) - 11.0).abs() < 0.01 && (clock(&lights, b) - 4.0).abs() < 0.01);
    let phase = |lights: &Lights, tile| lights.group(tile, 1).unwrap().lights[0].actphase;
    assert_eq!((phase(&lights, a), phase(&lights, b)), (6.0, 6.0));
    run(&mut lights, 4.0);
    assert_eq!((phase(&lights, a), phase(&lights, b)), (9.0, 6.0));
    lights.clear_tile(a);
    lights.add_object(a, 1, &program);
    assert_eq!(lights.lamp(lamp_b).phase, 6.0);
    lights.tie_lamp(a, 1, Some("0")).unwrap();
    run(&mut lights, 1.0);
    assert!((clock(&lights, a) - 1.0).abs() < 0.01 && (clock(&lights, b) - 9.0).abs() < 0.01);
}

/// §4.4
#[test]
fn a_frame_without_time_is_no_wrap_and_fires_no_jump_behind_the_clock() {
    let mut program = light_program(38.0, &[MAIN, SIDE]);
    program.stops = vec![jump(1, 5.0, true, 20.0)];
    let mut g = running(&program);
    let mut frame = 0;
    run(&mut g, 6.0, &mut frame);
    run(&mut g, 4.0, &mut frame);
    let at = g.ampeltime;
    assert!(at > 23.0);
    for _ in 0..5 {
        frame += 1;
        g.calculate(0.0, frame);
    }
    assert_eq!(g.ampeltime, at);
}
