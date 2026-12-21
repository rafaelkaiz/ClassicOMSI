//! Which vehicle and number a tour gets (§5.3): the depot groups of the AI lists and the
//! vehicle assignment files.

use hashbrown::HashSet;

use super::ailist::AiList;
use super::timetable::Timetable;
use super::vehicle::DelphiRandom;

/// `TRVFile`: one record of the map's vehicle assignment file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RvFile {
    /// `[valid]`: first and last day, as day numbers like `Today::date`.
    pub start_date: i32,
    pub end_date: i32,
    pub line: String,
    /// `[number_tour]`: (number, tour name).
    pub number_tour: Vec<(String, String)>,
    /// `[onlytypes]` and `[types_prefered]` fill one list of vehicle files, lower case.
    pub types_line: Vec<String>,
    /// 1 from `[onlytypes]`, the number of `[types_prefered]`; the later keyword wins.
    pub propability: f32,
}

impl RvFile {
    /// From the parsed file; `day` turns its `[valid]` numbers into day numbers.
    pub fn from_car_use(c: &omsi_timetable::CarUse, day: impl Fn(i32) -> i32) -> RvFile {
        let mut types: Vec<String> = c.only_types.iter().map(|t| t.to_lowercase()).collect();
        let mut propability = 1.0;
        if let Some((p, list)) = &c.types_prefered {
            propability = *p;
            types.extend(list.iter().map(|t| t.to_lowercase()));
        }
        RvFile {
            start_date: day(c.valid.0),
            end_date: day(c.valid.1),
            line: c.line.clone(),
            number_tour: c.number_tour.clone(),
            types_line: types,
            propability,
        }
    }
}

/// The registration numbers of the AI list's groups (`TAIGroupTyp.numbers`) and the file
/// names of its vehicles, beside `AiList`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fleet {
    /// The file of every `AiList::all_veh`, lower case.
    pub files: Vec<String>,
    /// Per group and per type entry of it, the type's numbers.
    pub numbers: Vec<Vec<Vec<String>>>,
    /// `noRVnumbers`: (group, number) pairs the assignment files have given out.
    pub no_rv: HashSet<(String, String)>,
}

impl Fleet {
    /// `fixedlist`: some type of the group has numbers (`AILists_Refresh` 0x782658).
    pub fn fixedlist(&self, group: usize) -> bool {
        self.numbers
            .get(group)
            .is_some_and(|g| g.iter().any(|t| !t.is_empty()))
    }

    fn numbers_of(&self, group: usize, typ: usize) -> &[String] {
        self.numbers
            .get(group)
            .and_then(|g| g.get(typ))
            .map_or(&[], |n| n.as_slice())
    }

    /// §5.3 `RefreshReservations` (0x73ce54): for every record in force, first its
    /// `[number_tour]` pairs, then for each tour of the line still without a number, with
    /// the record's probability, a free number of one of its types from the tour's group.
    pub fn refresh_reservations(
        &mut self,
        tt: &mut Timetable,
        ailist: &AiList,
        files: &[RvFile],
        date: i32,
        rng: &mut DelphiRandom,
    ) {
        for f in files
            .iter()
            .filter(|f| f.start_date <= date && date <= f.end_date)
        {
            let Some(line) = tt.lines.iter_mut().find(|l| l.name == f.line) else {
                continue;
            };
            for (number, tour) in &f.number_tour {
                let Some(t) = line.tours.iter_mut().find(|t| t.name == *tour) else {
                    continue;
                };
                let key = (t.aigroup.clone(), number.clone());
                if t.vehicle_nr_reservation.is_none() && !self.no_rv.contains(&key) {
                    t.vehicle_nr_reservation = Some(number.clone());
                    self.no_rv.insert(key);
                }
            }
            for t in line.tours.iter_mut() {
                if t.vehicle_nr_reservation.is_some() || rng.unit() > f.propability {
                    continue;
                }
                let Some(g) = t.aigroup_index else {
                    continue;
                };
                let Some(group) = ailist.groups.get(g) else {
                    continue;
                };
                let mut free: Vec<&String> = Vec::new();
                for file in &f.types_line {
                    let typ = group
                        .types
                        .iter()
                        .position(|ty| self.files.get(ty.vehicle) == Some(file));
                    let Some(typ) = typ else { continue };
                    free.extend(
                        self.numbers_of(g, typ)
                            .iter()
                            .filter(|n| !self.no_rv.contains(&(t.aigroup.clone(), (*n).clone()))),
                    );
                }
                if free.is_empty() {
                    continue;
                }
                let number = free[rng.below(free.len() as i32) as usize].clone();
                self.no_rv.insert((t.aigroup.clone(), number.clone()));
                t.vehicle_nr_reservation = Some(number);
            }
        }
    }

    /// `IsNumberReserved` (0x73c71c): a tour of this group has the number.
    pub fn is_number_reserved(tt: &Timetable, group: &str, number: &str) -> bool {
        tt.lines
            .iter()
            .flat_map(|l| &l.tours)
            .any(|t| t.aigroup == group && t.vehicle_nr_reservation.as_deref() == Some(number))
    }

    /// §5.3 `GetAIListVehAndNumberIndex` (0x73d538): the vehicle (index into `all_veh`) and
    /// number of a tour: its reservation in a depot group, else a draw by the group's
    /// counts, in a depot group among the numbers nobody carries or has reserved.
    pub fn veh_and_number(
        &self,
        tt: &Timetable,
        ailist: &AiList,
        line: usize,
        tour: usize,
        carried: &dyn Fn(&str) -> bool,
        rng: &mut DelphiRandom,
    ) -> Option<(usize, Option<String>)> {
        let t = tt.tour(line, tour)?;
        let g = t.aigroup_index?;
        let group = ailist.groups.get(g)?;
        if !self.fixedlist(g) {
            return Some((group.random_veh(rng)?, None));
        }
        if let Some(want) = &t.vehicle_nr_reservation {
            for (i, ty) in group.types.iter().enumerate() {
                if self.numbers_of(g, i).contains(want) {
                    return Some((ty.vehicle, Some(want.clone())));
                }
            }
        }
        let free: Vec<Vec<&String>> = (0..group.types.len())
            .map(|i| {
                self.numbers_of(g, i)
                    .iter()
                    .filter(|n| !carried(n) && !Fleet::is_number_reserved(tt, &t.aigroup, n))
                    .collect()
            })
            .collect();
        let total: usize = free.iter().map(|f| f.len()).sum();
        let mut r = rng.below(total as i32) as usize;
        for (i, f) in free.iter().enumerate() {
            if r < f.len() {
                let number = f[rng.below(f.len() as i32) as usize].clone();
                return Some((group.types[i].vehicle, Some(number)));
            }
            r -= f.len();
        }
        None
    }
}
