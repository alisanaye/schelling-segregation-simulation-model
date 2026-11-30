//! Application state: what the user is looking at and how it reacts to keys.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;

use crate::model::{
    sweep_tolerance, Model, Params, Sweep, SWEEP_SEEDS, SWEEP_STEPS, SWEEP_TOLERANCES,
};

/// The ways of colouring the lattice, plus the analysis chart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    /// Group membership.
    Blocks,
    /// Happy agents in quiet grey, unhappy ones in red.
    Unhappy,
    /// Local like-neighbour share as a heat gradient.
    Similarity,
    /// How much interface the groups share as tolerance changes.
    Frontier,
}

impl View {
    pub fn name(self) -> &'static str {
        match self {
            View::Blocks => "blocks",
            View::Unhappy => "unhappy",
            View::Similarity => "similarity",
            View::Frontier => "frontier",
        }
    }

    pub fn next(self) -> Self {
        match self {
            View::Blocks => View::Unhappy,
            View::Unhappy => View::Similarity,
            View::Similarity => View::Frontier,
            View::Frontier => View::Blocks,
        }
    }
}

/// A row of the parameter editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Occupancy,
    ShareA,
    Tolerance,
    Radius,
    Grid,
    Speed,
}

impl Field {
    pub const ALL: [Field; 6] = [
        Field::Occupancy,
        Field::ShareA,
        Field::Tolerance,
        Field::Radius,
        Field::Grid,
        Field::Speed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Field::Occupancy => "density",
            Field::ShareA => "group A share",
            Field::Tolerance => "tolerance",
            Field::Radius => "neighbourhood",
            Field::Grid => "lattice",
            Field::Speed => "speed",
        }
    }
}

/// Lattice sizes offered by the editor, from small and chunky to large.
const GRID_PRESETS: [(usize, usize); 6] =
    [(48, 24), (64, 32), (80, 40), (96, 48), (120, 60), (144, 72)];

/// A live draft of the parameters, edited before it is applied to the model.
pub struct Editor {
    pub cursor: usize,
    pub draft: Params,
    pub draft_speed: f64,
    /// Digits typed for the current row, if any.
    pub typing: String,
    was_running: bool,
}

impl Editor {
    pub fn field(&self) -> Field {
        Field::ALL[self.cursor.min(Field::ALL.len() - 1)]
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let len = Field::ALL.len() as isize;
        self.cursor = (self.cursor as isize + delta).rem_euclid(len) as usize;
        self.typing.clear();
    }

    /// The value as it appears in the editor.
    pub fn value_text(&self, field: Field) -> String {
        match field {
            Field::Occupancy => format!("{:>3.0}%", self.draft.occupancy * 100.0),
            Field::ShareA => format!("{:>3.0}%", self.draft.share_a * 100.0),
            Field::Tolerance => format!("{:>3.0}%", self.draft.tolerance * 100.0),
            Field::Radius => format!(
                "{}  ({})",
                self.draft.radius,
                if self.draft.radius == 1 {
                    "Moore · 8 neighbours"
                } else {
                    "wider neighbourhood"
                }
            ),
            Field::Grid => format!("{} × {}", self.draft.cols, self.draft.rows),
            Field::Speed => format!("{:.0} steps/s", self.draft_speed),
        }
    }

    /// Normalised value for the little bar drawn next to the row.
    pub fn meter(&self, field: Field) -> Option<f64> {
        match field {
            Field::Occupancy => Some(self.draft.occupancy),
            Field::ShareA => Some(self.draft.share_a),
            Field::Tolerance => Some(self.draft.tolerance / 0.9),
            Field::Radius => None,
            Field::Grid => None,
            Field::Speed => Some((self.draft_speed / 240.0).clamp(0.0, 1.0)),
        }
    }

    pub fn adjust(&mut self, dir: f64) {
        self.typing.clear();
        match self.field() {
            Field::Occupancy => {
                self.draft.occupancy = (self.draft.occupancy + dir * 0.05).clamp(0.20, 0.95)
            }
            Field::ShareA => {
                self.draft.share_a = (self.draft.share_a + dir * 0.05).clamp(0.05, 0.95)
            }
            Field::Tolerance => {
                self.draft.tolerance = (self.draft.tolerance + dir * 0.05).clamp(0.0, 0.90)
            }
            Field::Radius => {
                let radius = self.draft.radius as f64 + dir;
                self.draft.radius = radius.clamp(1.0, 3.0) as usize;
            }
            Field::Grid => {
                let current = GRID_PRESETS
                    .iter()
                    .position(|&g| g.0 == self.draft.cols && g.1 == self.draft.rows)
                    .unwrap_or(3) as isize;
                let len = GRID_PRESETS.len() as isize;
                let next = (current + dir as isize).clamp(0, len - 1) as usize;
                self.draft.cols = GRID_PRESETS[next].0;
                self.draft.rows = GRID_PRESETS[next].1;
            }
            Field::Speed => {
                self.draft_speed = if dir > 0.0 {
                    (self.draft_speed * 1.5).clamp(0.5, 240.0)
                } else {
                    (self.draft_speed / 1.5).clamp(0.5, 240.0)
                }
            }
        }
    }

    pub fn type_char(&mut self, ch: char) {
        if self.field() == Field::Grid {
            return;
        }
        if self.typing.len() < 6 {
            self.typing.push(ch);
        }
        self.commit_typing();
    }

    pub fn backspace(&mut self) {
        self.typing.pop();
        self.commit_typing();
    }

    fn commit_typing(&mut self) {
        let Ok(value) = self.typing.parse::<f64>() else {
            return;
        };
        match self.field() {
            Field::Occupancy => self.draft.occupancy = (value / 100.0).clamp(0.20, 0.95),
            Field::ShareA => self.draft.share_a = (value / 100.0).clamp(0.05, 0.95),
            Field::Tolerance => self.draft.tolerance = (value / 100.0).clamp(0.0, 0.90),
            Field::Radius => self.draft.radius = (value as usize).clamp(1, 3),
            Field::Speed => self.draft_speed = value.clamp(0.5, 240.0),
            Field::Grid => {}
        }
    }

    /// Agents that the drafted parameters would create.
    pub fn population(&self) -> (usize, usize, usize) {
        let cells = self.draft.cols * self.draft.rows;
        let agents = ((self.draft.occupancy * cells as f64).round() as usize).min(cells);
        let a = ((agents as f64) * self.draft.share_a).round() as usize;
        (agents, a, agents - a)
    }
}

pub struct App {
    pub model: Model,
    pub running: bool,
    pub view: View,
    /// Simulation steps per second.
    pub speed: f64,
    pub show_help: bool,
    /// Open parameter editor, if any.
    pub editor: Option<Editor>,
    /// Transient status message shown in the footer.
    pub flash: Option<(String, Instant)>,
    /// The measured tolerance → interface curve, once it is ready.
    pub sweep: Option<Sweep>,
    /// Lattices finished so far, and how many the sweep will run in total.
    pub sweep_progress: (usize, usize),
    /// The parameters the curve belongs to; a change makes it stale.
    sweep_key: Option<SweepKey>,
    sweep_rx: Option<Receiver<SweepMessage>>,
    next_step_at: Instant,
}

/// The part of `Params` the sweep depends on — everything but tolerance, which
/// is the quantity being varied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SweepKey {
    cols: usize,
    rows: usize,
    occupancy: u32,
    share_a: u32,
    radius: usize,
}

impl SweepKey {
    fn of(params: &Params) -> Self {
        Self {
            cols: params.cols,
            rows: params.rows,
            occupancy: (params.occupancy * 1000.0).round() as u32,
            share_a: (params.share_a * 1000.0).round() as u32,
            radius: params.radius,
        }
    }
}

enum SweepMessage {
    Progress(usize, usize),
    Done(Box<Sweep>),
}

impl App {
    pub fn new(params: Params, seed: u64) -> Self {
        Self {
            model: Model::new(params, seed),
            running: true,
            view: View::Blocks,
            speed: 6.0,
            show_help: false,
            editor: None,
            flash: None,
            sweep: None,
            sweep_progress: (0, 0),
            sweep_key: None,
            sweep_rx: None,
            next_step_at: Instant::now(),
        }
    }

    fn notify(&mut self, message: impl Into<String>) {
        self.flash = Some((message.into(), Instant::now()));
    }

    pub fn flash_message(&self, now: Instant) -> Option<&str> {
        match &self.flash {
            Some((message, at)) if now.duration_since(*at) < Duration::from_millis(2800) => {
                Some(message)
            }
            _ => None,
        }
    }

    fn restart_clock(&mut self) {
        self.next_step_at = Instant::now();
    }

    // -- the tolerance → interface sweep ------------------------------------

    /// Make sure a measured curve exists for the current lattice. A full pass
    /// runs 19 thresholds × 3 seeds of a fresh 120-round simulation, so it
    /// happens on a worker thread and the UI keeps drawing.
    pub fn ensure_sweep(&mut self) {
        let key = SweepKey::of(&self.model.params);
        if self.sweep_key == Some(key) {
            return;
        }
        self.start_sweep(key);
    }

    fn start_sweep(&mut self, key: SweepKey) {
        let params = self.model.params;
        let (tx, rx) = mpsc::channel();
        self.sweep = None;
        self.sweep_key = Some(key);
        self.sweep_progress = (0, SWEEP_TOLERANCES.len() * SWEEP_SEEDS.len());
        thread::spawn(move || {
            let progress = tx.clone();
            let sweep = sweep_tolerance(
                params,
                &SWEEP_TOLERANCES,
                &SWEEP_SEEDS,
                SWEEP_STEPS,
                |done, total| {
                    let _ = progress.send(SweepMessage::Progress(done, total));
                },
            );
            let _ = tx.send(SweepMessage::Done(Box::new(sweep)));
        });
        self.sweep_rx = Some(rx);
    }

    /// Collect whatever the worker produced since the last frame.
    pub fn poll_sweep(&mut self) {
        let mut messages = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = self.sweep_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(message) => messages.push(message),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        let mut done = false;
        for message in messages {
            match message {
                SweepMessage::Progress(finished, total) => {
                    if total > 0 {
                        self.sweep_progress = (finished, total);
                    }
                }
                SweepMessage::Done(sweep) => {
                    let runs = sweep.points.len() * sweep.seeds;
                    self.sweep_progress = (runs, runs);
                    self.sweep = Some(*sweep);
                    done = true;
                }
            }
        }
        if done || disconnected {
            self.sweep_rx = None;
        }
        if disconnected && self.sweep.is_none() {
            // The worker died before producing a curve: allow a retry.
            self.sweep_key = None;
        }
    }

    /// Block until the curve is ready. Only the off-screen renderer needs this.
    pub fn wait_for_sweep(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.sweep.is_none() && Instant::now() < deadline {
            self.poll_sweep();
            if self.sweep.is_none() {
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn toggle_run(&mut self) {
        self.running = !self.running;
        self.restart_clock();
        self.notify(if self.running { "running" } else { "paused" });
    }

    fn reseed(&mut self) {
        let seed = self.model.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        self.model.reseed(seed);
        self.restart_clock();
        self.notify(format!("fresh layout · seed {seed:016x}"));
    }

    fn replay(&mut self) {
        let seed = self.model.seed;
        self.model.reseed(seed);
        self.restart_clock();
        self.notify(format!("replaying seed {seed:016x}"));
    }

    fn nudge_tolerance(&mut self, delta: f64) {
        let tolerance = (self.model.params.tolerance + delta).clamp(0.0, 0.90);
        self.model.params.tolerance = tolerance;
        self.model.refresh_stats();
        self.notify(format!("tolerance {}%", (tolerance * 100.0).round()));
    }

    fn nudge_occupancy(&mut self, delta: f64) {
        let occupancy = (self.model.params.occupancy + delta).clamp(0.20, 0.95);
        self.model.params.occupancy = occupancy;
        let seed = self.model.seed;
        self.model.reseed(seed);
        self.restart_clock();
        self.notify(format!(
            "occupancy {}% · lattice re-initialised",
            (occupancy * 100.0).round()
        ));
    }

    fn nudge_speed(&mut self, up: bool) {
        self.speed = if up {
            (self.speed * 1.5).clamp(0.5, 240.0)
        } else {
            (self.speed / 1.5).clamp(0.5, 240.0)
        };
        self.restart_clock();
        self.notify(format!("speed {:.0} steps/s", self.speed));
    }

    pub fn open_editor(&mut self) {
        if self.editor.is_some() {
            return;
        }
        let was_running = self.running;
        self.running = false;
        self.editor = Some(Editor {
            cursor: 0,
            draft: self.model.params,
            draft_speed: self.speed,
            typing: String::new(),
            was_running,
        });
        self.notify("edit parameters · arrows change · type a number · enter applies");
    }

    fn close_editor(&mut self, apply: bool) {
        let Some(editor) = self.editor.take() else {
            return;
        };
        self.running = editor.was_running;
        if !apply {
            self.notify("cancelled");
            return;
        }

        let old = self.model.params;
        let layout_changed = old.cols != editor.draft.cols
            || old.rows != editor.draft.rows
            || (old.occupancy - editor.draft.occupancy).abs() > 1e-9
            || (old.share_a - editor.draft.share_a).abs() > 1e-9;

        self.model.params = editor.draft;
        self.speed = editor.draft_speed;
        if layout_changed {
            let seed = self.model.seed;
            self.model.reseed(seed);
            let (agents, a, b) = editor.population();
            self.notify(format!(
                "{}×{} · {agents} agents · A {a} / B {b} · re-mixed",
                editor.draft.cols, editor.draft.rows
            ));
        } else {
            self.model.refresh_stats();
            self.notify("parameters applied");
        }
        self.restart_clock();
    }

    fn editor_key(&mut self, code: KeyCode) {
        let mut action = 0;
        if let Some(editor) = self.editor.as_mut() {
            match code {
                KeyCode::Esc => action = 1,
                KeyCode::Enter => action = 2,
                KeyCode::Up | KeyCode::Char('k') => editor.move_cursor(-1),
                KeyCode::Down | KeyCode::Char('j') => editor.move_cursor(1),
                KeyCode::Left | KeyCode::Char('h') => editor.adjust(-1.0),
                KeyCode::Right | KeyCode::Char('l') => editor.adjust(1.0),
                KeyCode::Backspace => editor.backspace(),
                KeyCode::Char(ch) if ch.is_ascii_digit() || ch == '.' => editor.type_char(ch),
                _ => {}
            }
        }
        match action {
            1 => self.close_editor(false),
            2 => self.close_editor(true),
            _ => {}
        }
    }

    /// Handle one key press. Returns `true` when the app should exit.
    pub fn on_key(&mut self, code: KeyCode) -> bool {
        if self.editor.is_some() {
            self.editor_key(code);
            return false;
        }
        match code {
            KeyCode::Esc => {
                if self.show_help {
                    self.show_help = false;
                    return false;
                }
                return true;
            }
            KeyCode::Char('q') => return true,
            KeyCode::Char(' ') => self.toggle_run(),
            KeyCode::Char('e') | KeyCode::Char('p') => self.open_editor(),
            KeyCode::Char('s') => {
                self.model.step();
                self.notify("advanced one step");
            }
            KeyCode::Char('r') => self.reseed(),
            KeyCode::Char('R') => self.replay(),
            KeyCode::Char('+') | KeyCode::Char('=') => self.nudge_tolerance(0.05),
            KeyCode::Char('-') | KeyCode::Char('_') => self.nudge_tolerance(-0.05),
            KeyCode::Char('d') => self.nudge_occupancy(-0.05),
            KeyCode::Char('D') => self.nudge_occupancy(0.05),
            KeyCode::Char('[') => self.nudge_speed(false),
            KeyCode::Char(']') => self.nudge_speed(true),
            KeyCode::Char('v') => {
                self.view = self.view.next();
                self.notify(format!("view: {}", self.view.name()));
            }
            KeyCode::Char('1') => {
                self.view = View::Blocks;
                self.notify("view: blocks");
            }
            KeyCode::Char('2') => {
                self.view = View::Unhappy;
                self.notify("view: unhappy");
            }
            KeyCode::Char('3') => {
                self.view = View::Similarity;
                self.notify("view: similarity");
            }
            KeyCode::Char('4') => {
                self.view = View::Frontier;
                self.notify("view: frontier");
            }
            KeyCode::Char('?') | KeyCode::Char('h') => self.show_help = !self.show_help,
            _ => {}
        }
        false
    }

    /// Number of steps the model should advance by `now`.
    pub fn advance(&mut self, now: Instant) {
        if self.view == View::Frontier {
            self.ensure_sweep();
        }
        self.poll_sweep();

        if let Some((_, at)) = &self.flash {
            if now.duration_since(*at) > Duration::from_millis(3000) {
                self.flash = None;
            }
        }
        if !self.running {
            return;
        }

        let interval = Duration::from_secs_f64(1.0 / self.speed.max(0.1));
        let before = self.model.stats.unhappy;
        let mut budget = 64;
        while self.next_step_at <= now && budget > 0 {
            self.model.step();
            self.next_step_at += interval;
            budget -= 1;
        }
        // Never let the clock fall behind by more than one frame's worth of steps.
        if budget == 0 {
            self.next_step_at = now + interval;
        }

        // Stop on the satisfying frame: everyone has found a home.
        if before > 0 && self.model.stats.unhappy == 0 {
            self.running = false;
            self.notify(format!("everyone settled after {} rounds", self.model.step));
        }
    }

    /// How long the event loop may sleep before the next draw.
    pub fn timeout(&self, now: Instant) -> Duration {
        if self.running {
            self.next_step_at
                .saturating_duration_since(now)
                .clamp(Duration::from_millis(4), Duration::from_millis(200))
        } else {
            Duration::from_millis(200)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_sets_an_exact_percentage() {
        let mut app = App::new(Params::default(), 1);
        app.open_editor();
        let editor = app.editor.as_mut().unwrap();
        editor.cursor = 2; // tolerance
        editor.type_char('6');
        editor.type_char('2');
        assert!((editor.draft.tolerance - 0.62).abs() < 1e-9);
    }

    #[test]
    fn applying_a_density_change_reseeds_the_lattice() {
        let mut app = App::new(Params::default(), 5);
        app.open_editor();
        app.editor.as_mut().unwrap().adjust(-1.0); // 80% -> 75%
        app.close_editor(true);

        assert!((app.model.params.occupancy - 0.75).abs() < 1e-9);
        let expected =
            (0.75 * (app.model.params.cols * app.model.params.rows) as f64).round() as usize;
        assert_eq!(app.model.stats.agents, expected);
        assert_eq!(
            app.model.step, 0,
            "a re-mixed lattice starts from round zero"
        );
    }

    #[test]
    fn group_shares_are_respected() {
        let mut app = App::new(Params::default(), 9);
        app.open_editor();
        {
            let editor = app.editor.as_mut().unwrap();
            editor.cursor = 1; // group A share
            editor.type_char('2');
            editor.type_char('5');
        }
        app.close_editor(true);
        let stats = &app.model.stats;
        assert!(stats.agents > 0);
        let share = stats.a as f64 / stats.agents as f64;
        assert!((share - 0.25).abs() < 0.01, "share was {share}");
    }

    #[test]
    fn escape_cancels_without_touching_the_model() {
        let mut app = App::new(Params::default(), 3);
        let before = app.model.params;
        app.open_editor();
        app.editor.as_mut().unwrap().adjust(1.0);
        app.close_editor(false);
        assert_eq!(app.model.params.occupancy, before.occupancy);
    }
}
