//! The map's entry points as a list to choose from: by name, searched, in pages.

pub const PER_PAGE: usize = 10;

/// The map's entry points by name, in the order Omsi.exe's list shows them: each name once
/// with its places in global.cfg's order (an entry point without a name stands alone).
pub fn spot_groups(points: &[crate::global::EntryPoint]) -> Vec<(Option<String>, Vec<usize>)> {
    let mut groups: Vec<(Option<String>, Vec<usize>)> = Vec::new();
    for (i, e) in points.iter().enumerate() {
        let name = e.name.trim();
        if name.is_empty() {
            groups.push((None, vec![i]));
        } else if let Some(g) = groups.iter_mut().find(|g| {
            g.0.as_deref()
                .is_some_and(|n| n.to_lowercase() == name.to_lowercase())
        }) {
            g.1.push(i);
        } else {
            groups.push((Some(name.to_string()), vec![i]));
        }
    }
    // (the nameless ones after the names, in their own order)
    groups.sort_by(|a, b| match (&a.0, &b.0) {
        (Some(x), Some(y)) => omsi_cfg::collate::windows_cmp(x, y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1[0].cmp(&b.1[0]),
    });
    groups
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub name: String,
    pub first: usize,
    pub metres: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spots {
    pub spots: Vec<Spot>,
    pub query: String,
    pub page: usize,
    pub chosen: Option<usize>,
}

impl Spots {
    pub fn found(&self) -> Vec<&Spot> {
        let words: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.spots
            .iter()
            .filter(|s| {
                let name = s.name.to_lowercase();
                words.iter().all(|w| name.contains(w))
            })
            .collect()
    }

    pub fn pages(&self) -> usize {
        self.found().len().div_ceil(PER_PAGE).max(1)
    }

    pub fn turn(&mut self, by: isize) {
        self.page = self
            .page
            .saturating_add_signed(by)
            .min(self.pages().saturating_sub(1));
    }

    pub fn search(&mut self, query: &str) {
        self.query = query.to_string();
        self.page = 0;
        if !self.found().iter().any(|s| Some(s.first) == self.chosen) {
            self.chosen = None;
        }
    }

    pub fn step(&mut self, by: isize) {
        let found = self.found();
        if found.is_empty() {
            return;
        }
        let now = found.iter().position(|s| Some(s.first) == self.chosen);
        let to = match now {
            Some(i) => i.saturating_add_signed(by).min(found.len() - 1),
            None => (self.page * PER_PAGE).min(found.len() - 1),
        };
        self.chosen = Some(found[to].first);
        self.page = to / PER_PAGE;
    }
}
