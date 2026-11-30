//! schelling-tui — an interactive terminal simulator of Schelling's model of
//! segregation.
//!
//! Run it with no arguments for the TUI. Two extra modes exist for testing and
//! for generating documentation previews:
//!
//! ```text
//! schelling-tui                     interactive dashboard
//! schelling-tui --headless 400      print the convergence table, no TUI
//! schelling-tui --dump out.json     render one frame off-screen to JSON
//! ```

mod app;
mod model;
mod preview;
mod ui;

use std::io::{self, Stdout};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use app::App;
use model::Params;

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("schelling-tui {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return Ok(());
    }
    let params = params_from_args(&args);

    if let Some(path) = value(&args, "--dump") {
        let (width, height) =
            parse_size(&value(&args, "--size").unwrap_or_else(|| "150x44".to_string()));
        let steps = value(&args, "--steps")
            .and_then(|v| v.parse().ok())
            .unwrap_or(240);
        let seed = value(&args, "--seed")
            .and_then(|v| v.parse().ok())
            .unwrap_or(7);
        let view = value(&args, "--view").unwrap_or_else(|| "blocks".to_string());
        let running = args.iter().any(|a| a == "--run");
        let editor = args.iter().any(|a| a == "--editor");
        return preview::dump(
            &path,
            App::new(params, seed),
            preview::RenderSpec {
                width: width.clamp(88, 300),
                height: height.clamp(30, 120),
                steps,
                view: &view,
                running,
                editor,
            },
        );
    }
    if args.iter().any(|a| a == "--headless") {
        let steps = value(&args, "--headless")
            .and_then(|v| v.parse().ok())
            .unwrap_or(400);
        return run_headless(params, steps);
    }
    if args.iter().any(|a| a == "--sweep") {
        return run_sweep(params);
    }

    run_tui(params)
}

fn params_from_args(args: &[String]) -> Params {
    let mut params = Params::default();
    if let Some(size) = value(args, "--grid") {
        let (cols, rows) = parse_size(&size);
        params.cols = cols as usize;
        params.rows = rows as usize;
    }
    if let Some(v) = value(args, "--tolerance").and_then(|v| v.parse::<f64>().ok()) {
        params.tolerance = v.clamp(0.0, 0.95);
    }
    if let Some(v) = value(args, "--occupancy").and_then(|v| v.parse::<f64>().ok()) {
        params.occupancy = v.clamp(0.05, 1.0);
    }
    if let Some(v) = value(args, "--share-a").and_then(|v| v.parse::<f64>().ok()) {
        params.share_a = v.clamp(0.0, 1.0);
    }
    if let Some(v) = value(args, "--radius").and_then(|v| v.parse::<usize>().ok()) {
        params.radius = v.clamp(1, 3);
    }
    params
}

fn parse_size(raw: &str) -> (u16, u16) {
    let mut parts = raw.split(['x', 'X', '*']);
    let cols = parts
        .next()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(96);
    let rows = parts
        .next()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(48);
    (cols.clamp(8, 400), rows.clamp(8, 200))
}

fn print_help() {
    println!(
        "schelling-tui — Schelling's model of segregation in the terminal\n\
         \n\
         USAGE:\n\
         \x20 schelling-tui                          interactive dashboard\n\
         \x20 schelling-tui --headless <steps>        print a convergence table\n\
         \x20 schelling-tui --sweep                   print the tolerance -> interface curve\n\
         \x20 schelling-tui --dump <file> [--size WxH] [--steps N] [--view blocks|unhappy|similarity|frontier] [--run]\n\
         \x20 schelling-tui --version | --help\n\
         \n\
         KEYS:\n\
         \x20 space   run / pause\n\
         \x20 s       advance a single step\n\
         \x20 r       fresh random layout (new seed)\n\
         \x20 R       replay the current seed\n\
         \x20 + / -   tolerance by 5%\n\
         \x20 d / D   occupancy by 5%\n\
         \x20 [ / ]   slower / faster\n\
         \x20 v       cycle view: blocks, unhappy, similarity, frontier\n\
         \x20 1 2 3 4 jump to a view\n\
         \x20 ?       help overlay\n\
         \x20 q / esc quit\n\
         \n\
         The frontier view plots the number of A|B cell edges against the\n\
         tolerance threshold, averaged over three seeds."
    );
}

fn run_headless(params: Params, steps: usize) -> io::Result<()> {
    let mut app = App::new(params, 1);
    println!(
        "{:>5}  {:>8}  {:>10}  {:>8}  {:>8}  {:>8}",
        "step", "unhappy", "like", "dissim", "edges", "moves"
    );
    println!("{}", "-".repeat(56));
    let mut moves = 0;
    for i in 0..=steps {
        if i > 0 {
            moves = app.model.step();
        }
        if i == 0 || i % (steps / 10).max(1) == 0 || i == steps {
            let s = &app.model.stats;
            println!(
                "{:>5}  {:>8}  {:>10.3}  {:>8.3}  {:>8}  {:>8}",
                i, s.unhappy, s.like_neighbour, s.dissimilarity, s.boundary, moves
            );
        }
    }
    Ok(())
}

fn run_sweep(params: Params) -> io::Result<()> {
    println!(
        "{:>6}  {:>8}  {:>8}  {:>8}  {:>9}",
        "tol", "edges", "like", "dissim", "unhappy"
    );
    println!("{}", "-".repeat(46));
    let sweep = model::sweep_tolerance(
        params,
        &model::SWEEP_TOLERANCES,
        &model::SWEEP_SEEDS,
        model::SWEEP_STEPS,
        |_, _| {},
    );
    for point in &sweep.points {
        println!(
            "{:>5.0}%  {:>8.0}  {:>8.3}  {:>8.3}  {:>8.1}%",
            point.tolerance * 100.0,
            point.boundary,
            point.like,
            point.dissimilarity,
            point.unhappy * 100.0
        );
    }
    Ok(())
}

fn run_tui(params: Params) -> io::Result<()> {
    enable_virtual_terminal();
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, Hide)?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let mut app = App::new(params, clock_seed());
    let outcome = event_loop(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, Show)?;
    terminal.show_cursor()?;
    outcome
}

fn event_loop(terminal: &mut Terminal<CrosstermBackend<Stdout>>, app: &mut App) -> io::Result<()> {
    loop {
        terminal.draw(|frame| ui::draw(frame, app))?;

        let now = Instant::now();
        let timeout = app.timeout(now);
        if event::poll(timeout)? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    if app.on_key(key.code) {
                        return Ok(());
                    }
                }
                Event::Resize(_, _) => {}
                _ => {}
            }
        }

        app.advance(Instant::now());
    }
}

fn clock_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5EED)
        | 1
}

fn value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// Windows consoles need to opt into ANSI escape processing; without this the
/// alternate screen and every colour would be printed as literal text.
#[cfg(windows)]
fn enable_virtual_terminal() {
    use std::ffi::c_void;

    extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn GetConsoleMode(handle: *mut c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: *mut c_void, mode: u32) -> i32;
    }

    const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0u32;
        if GetConsoleMode(handle, &mut mode) != 0 {
            SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

#[cfg(not(windows))]
fn enable_virtual_terminal() {}

/// Keep the import used on every platform.
#[allow(dead_code)]
const _: Duration = Duration::from_secs(0);
