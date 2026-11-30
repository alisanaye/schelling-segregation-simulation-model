//! Headless rendering used for previews and for checking the layout without a
//! real terminal: draws one frame into an off-screen buffer and serialises it.

use std::fs;
use std::io;

use ratatui::backend::TestBackend;
use ratatui::style::Color;
use ratatui::Terminal;

use crate::app::{App, View};
use crate::ui;

/// Render a frame after `steps` simulation rounds and write it as JSON (plus a
/// plain-text sibling for quick inspection).
/// Everything the off-screen renderer needs besides the app itself.
pub struct RenderSpec<'a> {
    pub width: u16,
    pub height: u16,
    pub steps: usize,
    pub view: &'a str,
    pub running: bool,
    pub editor: bool,
}

pub fn dump(path: &str, mut app: App, spec: RenderSpec<'_>) -> io::Result<()> {
    let width = spec.width;
    let height = spec.height;
    app.running = spec.running;
    app.view = match spec.view {
        "unhappy" => View::Unhappy,
        "similarity" => View::Similarity,
        "frontier" => View::Frontier,
        _ => View::Blocks,
    };
    for _ in 0..spec.steps {
        app.model.step();
    }
    if app.view == View::Frontier {
        app.ensure_sweep();
        app.wait_for_sweep();
    }
    if spec.editor {
        app.open_editor();
    }

    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| ui::draw(frame, &app))?;

    let buffer = terminal.backend().buffer();
    let mut json = String::new();
    json.push_str(&format!(
        "{{\"width\":{width},\"height\":{height},\"rows\":["
    ));
    for y in 0..height {
        if y > 0 {
            json.push(',');
        }
        json.push('[');
        for x in 0..width {
            if x > 0 {
                json.push(',');
            }
            let cell = &buffer[(x, y)];
            let symbol = cell.symbol().replace('\\', "\\\\").replace('"', "\\\"");
            json.push_str(&format!(
                "{{\"s\":\"{symbol}\",\"f\":{},\"b\":{}}}",
                color_json(cell.fg),
                color_json(cell.bg)
            ));
        }
        json.push(']');
    }
    json.push_str("]}");
    fs::write(path, json)?;

    let mut text = String::new();
    for y in 0..height {
        for x in 0..width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    let txt_path = format!("{path}.txt");
    fs::write(&txt_path, text)?;

    println!(
        "wrote {path} and {txt_path} ({width}×{height}, {} steps)",
        spec.steps
    );
    Ok(())
}

fn color_json(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("[{r},{g},{b}]"),
        Color::Black => "[0,0,0]".into(),
        Color::White => "[255,255,255]".into(),
        Color::Gray => "[128,128,128]".into(),
        Color::DarkGray => "[64,64,64]".into(),
        Color::Red => "[255,0,0]".into(),
        Color::Green => "[0,255,0]".into(),
        Color::Yellow => "[255,255,0]".into(),
        Color::Blue => "[0,0,255]".into(),
        Color::Magenta => "[255,0,255]".into(),
        Color::Cyan => "[0,255,255]".into(),
        _ => "null".into(),
    }
}
