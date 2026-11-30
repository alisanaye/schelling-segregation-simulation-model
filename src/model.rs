//! The simulation core: a classic Schelling segregation lattice.
//!
//! The lattice holds agents of two groups plus empty cells. An agent is
//! *happy* when the fraction of same-group members among its Moore
//! neighbours is at least `tolerance`. Every round, unhappy agents relocate
//! to a random empty cell. Nothing else in the model prefers segregation.

use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};

/// What occupies a lattice cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Occupant {
    Empty,
    A,
    B,
}

impl Occupant {
    pub fn is_agent(self) -> bool {
        matches!(self, Occupant::A | Occupant::B)
    }
}

/// Tunable parameters of the lattice and of the agents' preferences.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub cols: usize,
    pub rows: usize,
    /// Fraction of cells that are occupied (0..1).
    pub occupancy: f64,
    /// Minimum share of like neighbours an agent needs in order to be happy.
    pub tolerance: f64,
    /// Fraction of agents belonging to group A.
    pub share_a: f64,
    /// Moore-neighbourhood radius (1 = the eight surrounding cells).
    pub radius: usize,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            cols: 96,
            rows: 48,
            occupancy: 0.80,
            tolerance: 0.45,
            share_a: 0.5,
            radius: 1,
        }
    }
}

impl Params {
    pub fn cells(&self) -> usize {
        self.cols * self.rows
    }
}

/// Aggregate measurements of the current lattice, recomputed after each step.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub agents: usize,
    pub a: usize,
    pub b: usize,
    pub empty: usize,
    pub unhappy: usize,
    pub moves: usize,
    /// Mean share of like neighbours over all agents (0..1).
    pub like_neighbour: f64,
    /// Index of dissimilarity computed over coarse blocks (0..1).
    pub dissimilarity: f64,
    /// Length of the interface between the groups: every shared cell edge that
    /// has an A on one side and a B on the other counts once.
    pub boundary: usize,
    /// Distribution of the agents' local like-neighbour shares, ten bins.
    pub share_bins: [usize; 10],
}

impl Stats {
    pub fn happy(&self) -> usize {
        self.agents.saturating_sub(self.unhappy)
    }

    /// Share of agents that are currently happy (0..1).
    pub fn happy_share(&self) -> f64 {
        if self.agents == 0 {
            0.0
        } else {
            self.happy() as f64 / self.agents as f64
        }
    }

    pub fn unhappy_share(&self) -> f64 {
        if self.agents == 0 {
            0.0
        } else {
            self.unhappy as f64 / self.agents as f64
        }
    }
}

/// The evolving state of the model.
pub struct Model {
    pub params: Params,
    pub cells: Vec<Occupant>,
    pub seed: u64,
    pub step: usize,
    pub stats: Stats,
    /// History of `like_neighbour` scaled to 0..=1000, for sparklines.
    pub like_hist: Vec<u64>,
    /// History of `dissimilarity` scaled to 0..=1000, for sparklines.
    pub dissim_hist: Vec<u64>,
    found_home: usize,
    moved_last: usize,
    rng: StdRng,
}

impl Model {
    pub fn new(params: Params, seed: u64) -> Self {
        let mut model = Self {
            params,
            cells: vec![Occupant::Empty; params.cells()],
            seed,
            step: 0,
            stats: Stats::default(),
            like_hist: Vec::new(),
            dissim_hist: Vec::new(),
            found_home: 0,
            moved_last: 0,
            rng: StdRng::seed_from_u64(seed),
        };
        model.populate(seed);
        model
    }

    /// Rebuild the lattice from scratch with a fresh random arrangement.
    pub fn reseed(&mut self, seed: u64) {
        self.populate(seed);
    }

    fn populate(&mut self, seed: u64) {
        self.seed = seed;
        self.rng = StdRng::seed_from_u64(seed);
        self.step = 0;
        self.found_home = 0;
        self.moved_last = 0;
        self.like_hist.clear();
        self.dissim_hist.clear();

        let n = self.params.cells();
        self.cells.clear();
        self.cells.resize(n, Occupant::Empty);

        let agents = ((self.params.occupancy.clamp(0.0, 1.0) * n as f64).round() as usize).min(n);
        let group_a = ((agents as f64) * self.params.share_a.clamp(0.0, 1.0)).round() as usize;

        let mut sites: Vec<usize> = (0..n).collect();
        sites.shuffle(&mut self.rng);
        for (k, &site) in sites.iter().take(agents).enumerate() {
            self.cells[site] = if k < group_a {
                Occupant::A
            } else {
                Occupant::B
            };
        }

        self.refresh_stats();
    }

    #[inline]
    pub fn idx(&self, x: usize, y: usize) -> usize {
        y * self.params.cols + x
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> Occupant {
        self.cells[self.idx(x, y)]
    }

    /// Number of A and B agents in the Moore neighbourhood around `(x, y)`.
    pub fn neighbour_counts(&self, x: usize, y: usize) -> (usize, usize) {
        let p = &self.params;
        let r = p.radius as isize;
        let (mut a, mut b) = (0usize, 0usize);
        for dy in -r..=r {
            for dx in -r..=r {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx < 0 || ny < 0 || nx >= p.cols as isize || ny >= p.rows as isize {
                    continue;
                }
                match self.cells[ny as usize * p.cols + nx as usize] {
                    Occupant::A => a += 1,
                    Occupant::B => b += 1,
                    Occupant::Empty => {}
                }
            }
        }
        (a, b)
    }

    /// Share of like neighbours for the agent at `(x, y)`, if any.
    ///
    /// An agent with no neighbours at all is considered fully comfortable.
    pub fn like_share(&self, x: usize, y: usize) -> Option<f64> {
        let who = self.get(x, y);
        if !who.is_agent() {
            return None;
        }
        let (a, b) = self.neighbour_counts(x, y);
        let total = a + b;
        if total == 0 {
            return Some(1.0);
        }
        let like = if who == Occupant::A { a } else { b };
        Some(like as f64 / total as f64)
    }

    pub fn is_happy(&self, x: usize, y: usize) -> bool {
        match self.like_share(x, y) {
            Some(share) => share + 1e-9 >= self.params.tolerance,
            None => false,
        }
    }

    /// Advance the simulation by one round. Returns the number of relocations.
    pub fn step(&mut self) -> usize {
        let p = self.params;
        let mut unhappy: Vec<(usize, usize)> = Vec::new();
        let mut empty: Vec<usize> = Vec::new();

        for y in 0..p.rows {
            for x in 0..p.cols {
                match self.get(x, y) {
                    Occupant::Empty => empty.push(self.idx(x, y)),
                    _ => {
                        if !self.is_happy(x, y) {
                            unhappy.push((x, y));
                        }
                    }
                }
            }
        }

        let mut moved = 0;
        if !unhappy.is_empty() && !empty.is_empty() {
            unhappy.shuffle(&mut self.rng);
            empty.shuffle(&mut self.rng);

            for &(x, y) in &unhappy {
                if empty.is_empty() {
                    break;
                }
                let slot = self.rng.gen_range(0..empty.len());
                let target = empty.swap_remove(slot);
                let source = self.idx(x, y);
                if self.cells[source].is_agent() && self.cells[target] == Occupant::Empty {
                    self.cells.swap(source, target);
                    empty.push(source);
                    moved += 1;
                }
            }
        }

        self.step += 1;
        self.found_home += moved;
        self.moved_last = moved;
        self.refresh_stats();
        moved
    }

    /// Recompute every aggregate measurement and append to the histories.
    pub fn refresh_stats(&mut self) {
        let p = self.params;
        let (mut a, mut b, mut unhappy, mut sum, mut counted) =
            (0usize, 0usize, 0usize, 0.0f64, 0usize);
        let mut share_bins = [0usize; 10];
        let mut boundary = 0usize;

        for y in 0..p.rows {
            for x in 0..p.cols {
                match self.get(x, y) {
                    Occupant::Empty => {}
                    who => {
                        if who == Occupant::A {
                            a += 1;
                        } else {
                            b += 1;
                        }
                        // Interface: count each A|B edge once, from the cell on
                        // the left or the top of the pair.
                        if x + 1 < p.cols {
                            let east = self.get(x + 1, y);
                            if east != Occupant::Empty && east != who {
                                boundary += 1;
                            }
                        }
                        if y + 1 < p.rows {
                            let south = self.get(x, y + 1);
                            if south != Occupant::Empty && south != who {
                                boundary += 1;
                            }
                        }
                        let (na, nb) = self.neighbour_counts(x, y);
                        let total = na + nb;
                        let share = if total == 0 {
                            1.0
                        } else if who == Occupant::A {
                            na as f64 / total as f64
                        } else {
                            nb as f64 / total as f64
                        };
                        sum += share;
                        counted += 1;
                        share_bins[((share * 10.0) as usize).min(9)] += 1;
                        if share + 1e-9 < p.tolerance {
                            unhappy += 1;
                        }
                    }
                }
            }
        }

        let agents = a + b;
        let like = if counted > 0 {
            sum / counted as f64
        } else {
            0.0
        };
        let dissim = self.dissimilarity(a, b);

        self.stats = Stats {
            agents,
            a,
            b,
            empty: p.cells().saturating_sub(agents),
            unhappy,
            moves: self.moved_last,
            like_neighbour: like,
            dissimilarity: dissim,
            boundary,
            share_bins,
        };

        self.like_hist.push((like * 1000.0).round() as u64);
        self.dissim_hist.push((dissim * 1000.0).round() as u64);
        if self.like_hist.len() > 400 {
            self.like_hist.remove(0);
        }
        if self.dissim_hist.len() > 400 {
            self.dissim_hist.remove(0);
        }
    }

    /// Index of dissimilarity computed over a coarse block partition.
    ///
    /// Blocks of 10x10 cells make the index sensitive to broad spatial
    /// unevenness rather than to single-cell noise.
    fn dissimilarity(&self, total_a: usize, total_b: usize) -> f64 {
        if total_a == 0 || total_b == 0 {
            return 0.0;
        }
        let p = self.params;
        let bs = 10usize;
        let (ta, tb) = (total_a as f64, total_b as f64);
        let mut sum = 0.0;

        let mut by = 0;
        while by < p.rows {
            let mut bx = 0;
            while bx < p.cols {
                let (mut ba, mut bb) = (0.0f64, 0.0f64);
                for y in by..(by + bs).min(p.rows) {
                    for x in bx..(bx + bs).min(p.cols) {
                        match self.cells[y * p.cols + x] {
                            Occupant::A => ba += 1.0,
                            Occupant::B => bb += 1.0,
                            Occupant::Empty => {}
                        }
                    }
                }
                sum += (ba / ta - bb / tb).abs();
                bx += bs;
            }
            by += bs;
        }
        (0.5 * sum).clamp(0.0, 1.0)
    }

    /// Fraction of agents that has ever moved, for the status panel.
    pub fn moved_fraction(&self) -> f64 {
        if self.stats.agents == 0 {
            0.0
        } else {
            self.found_home as f64 / self.stats.agents as f64
        }
    }
}

// ---------------------------------------------------------------------------
// the tolerance → interface sweep
// ---------------------------------------------------------------------------

/// Tolerance values sampled by the sweep: 0% to 90% in five-point steps.
pub const SWEEP_TOLERANCES: [f64; 19] = [
    0.00, 0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.35, 0.40, 0.45, 0.50, 0.55, 0.60, 0.65, 0.70, 0.75,
    0.80, 0.85, 0.90,
];

/// Lattices averaged at each tolerance, so the curve is not one lucky layout.
pub const SWEEP_SEEDS: [u64; 3] = [0x5E11_0001, 0x5E11_0002, 0x5E11_0003];

/// Rounds every sampled lattice runs before it is measured.
pub const SWEEP_STEPS: usize = 120;

/// One measured point of the sweep.
#[derive(Clone, Copy, Debug, Default)]
pub struct SweepPoint {
    pub tolerance: f64,
    /// Mean number of A|B cell edges after the last round.
    pub boundary: f64,
    pub like: f64,
    pub dissimilarity: f64,
    /// Mean share of agents still unhappy in the last round (0..1). A point
    /// with a large share never settled: its interface is a snapshot, not an
    /// equilibrium.
    pub unhappy: f64,
}

/// The whole curve, plus the settings it was measured with.
#[derive(Clone, Debug)]
pub struct Sweep {
    pub points: Vec<SweepPoint>,
    pub seeds: usize,
    pub steps: usize,
    pub cols: usize,
    pub rows: usize,
}

impl Sweep {
    pub fn peak(&self) -> f64 {
        self.points
            .iter()
            .map(|p| p.boundary)
            .fold(0.0, f64::max)
            .max(1.0)
    }

    /// The measured interface at, or nearest to, `tolerance`.
    pub fn nearest(&self, tolerance: f64) -> Option<SweepPoint> {
        self.points
            .iter()
            .copied()
            .min_by(|a, b| {
                (a.tolerance - tolerance)
                    .abs()
                    .partial_cmp(&(b.tolerance - tolerance).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    }
}

/// Run a fresh lattice for every tolerance in `tolerances` and measure how much
/// interface is left. `progress(done, total)` is called after each lattice.
pub fn sweep_tolerance(
    base: Params,
    tolerances: &[f64],
    seeds: &[u64],
    steps: usize,
    mut progress: impl FnMut(usize, usize),
) -> Sweep {
    let total = tolerances.len() * seeds.len().max(1);
    let mut done = 0usize;
    let mut points = Vec::with_capacity(tolerances.len());

    for &tolerance in tolerances {
        let mut point = SweepPoint {
            tolerance,
            ..SweepPoint::default()
        };
        for &seed in seeds {
            let mut params = base;
            params.tolerance = tolerance;
            let mut model = Model::new(params, seed);
            for _ in 0..steps {
                model.step();
            }
            let s = &model.stats;
            point.boundary += s.boundary as f64;
            point.like += s.like_neighbour;
            point.dissimilarity += s.dissimilarity;
            point.unhappy += s.unhappy_share();
            done += 1;
            progress(done, total);
        }
        let n = seeds.len().max(1) as f64;
        point.boundary /= n;
        point.like /= n;
        point.dissimilarity /= n;
        point.unhappy /= n;
        points.push(point);
    }

    Sweep {
        points,
        seeds: seeds.len(),
        steps,
        cols: base.cols,
        rows: base.rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn population_is_conserved() {
        let mut model = Model::new(Params::default(), 11);
        let (a, b) = (model.stats.a, model.stats.b);
        for _ in 0..50 {
            model.step();
        }
        assert_eq!(model.stats.a, a);
        assert_eq!(model.stats.b, b);
        assert_eq!(model.stats.agents, a + b);
    }

    #[test]
    fn same_seed_same_lattice() {
        let a = Model::new(Params::default(), 7);
        let b = Model::new(Params::default(), 7);
        assert_eq!(a.cells, b.cells);
    }

    #[test]
    fn separation_emerges() {
        let mut model = Model::new(Params::default(), 3);
        let start = model.stats.like_neighbour;
        for _ in 0..400 {
            model.step();
        }
        // A mild preference must still lead to strong like-neighbour shares.
        assert!(
            model.stats.like_neighbour > start + 0.15,
            "like_neighbour {} did not grow from {}",
            model.stats.like_neighbour,
            start
        );
        assert!(model.stats.like_neighbour > 0.75);
    }

    #[test]
    fn interface_counts_every_group_contact_once() {
        let params = Params {
            cols: 4,
            rows: 2,
            occupancy: 1.0,
            tolerance: 0.5,
            share_a: 0.5,
            radius: 1,
        };
        let mut model = Model::new(params, 1);
        for y in 0..2 {
            for x in 0..4 {
                let cell = model.idx(x, y);
                model.cells[cell] = if x < 2 {
                    Occupant::A
                } else {
                    Occupant::B
                };
            }
        }
        model.refresh_stats();
        // Two rows of `AA|BB`: one vertical A|B edge in each row.
        assert_eq!(model.stats.boundary, 2);

        // A checkerboard is all interface: four A|B edges in a 2×2 block.
        let params = Params { cols: 2, rows: 2, ..params };
        let mut model = Model::new(params, 1);
        for (cell, who) in [
            Occupant::A,
            Occupant::B,
            Occupant::B,
            Occupant::A,
        ]
        .into_iter()
        .enumerate()
        {
            model.cells[cell] = who;
        }
        model.refresh_stats();
        assert_eq!(model.stats.boundary, 4);
    }

    #[test]
    fn setting_down_shrinks_the_interface() {
        let mut model = Model::new(Params::default(), 5);
        let mixed = model.stats.boundary;
        for _ in 0..40 {
            model.step();
        }
        assert!(
            model.stats.boundary < mixed,
            "interface {} did not fall from {}",
            model.stats.boundary,
            mixed
        );
        assert!(model.stats.boundary > 0, "the groups still touch somewhere");
    }

    #[test]
    fn the_sweep_covers_every_tolerance() {
        let params = Params {
            cols: 32,
            rows: 16,
            ..Params::default()
        };
        let sweep = sweep_tolerance(params, &SWEEP_TOLERANCES[..3], &[1, 2], 10, |done, total| {
            assert!(done <= total);
        });
        assert_eq!(sweep.points.len(), 3);
        assert_eq!(sweep.seeds, 2);
        assert_eq!(sweep.steps, 10);
        for point in &sweep.points {
            assert!(point.boundary > 0.0);
            assert!((0.0..=1.0).contains(&point.unhappy));
        }
    }
}
