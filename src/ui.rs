//! Rendering: a dark, high-contrast dashboard built out of ratatui primitives.
//!
//! The lattice is painted with half-block characters (upper half `▀`, the
//! foreground colour for the top pixel and the background colour for the
//! bottom one) so that every lattice cell becomes a square pixel.

use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Axis, Block, BorderType, Borders, Chart, Clear, Dataset, Gauge, GraphType, Paragraph, Sparkline,
    Wrap,
};
use ratatui::Frame;

use crate::app::{App, Editor, Field, View};
use crate::model::Occupant;

const CANVAS: Color = Color::Rgb(9, 12, 18);
const PANEL_BG: Color = Color::Rgb(13, 17, 25);
const DIM: Color = Color::Rgb(45, 55, 72);
const MUTED: Color = Color::Rgb(113, 128, 150);
const TEXT: Color = Color::Rgb(226, 232, 240);
const GROUP_A: Color = Color::Rgb(96, 165, 250);
const GROUP_B: Color = Color::Rgb(251, 146, 60);
const ACCENT: Color = Color::Rgb(94, 234, 212);
const RED: Color = Color::Rgb(255, 84, 84);
const AMBER: Color = Color::Rgb(250, 204, 21);
const GREEN: Color = Color::Rgb(52, 211, 153);
const EMPTY_PX: Color = Color::Rgb(18, 23, 32);

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    f.render_widget(Block::default().style(Style::new().bg(CANVAS)), area);

    if area.width < 92 || area.height < 32 {
        draw_too_small(f, area);
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(12),
            Constraint::Length(5),
            Constraint::Length(2),
        ])
        .split(area);

    draw_header(f, rows[0], app);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(40), Constraint::Length(46)])
        .split(rows[1]);

    draw_lattice_or_chart(f, body[0], app);
    draw_sidebar(f, body[1], app);
    draw_timeline(f, rows[2], app);
    draw_footer(f, rows[3], app);

    if app.show_help {
        draw_help(f, area);
    }
    if let Some(editor) = &app.editor {
        draw_editor(f, area, editor);
    }
}

// ---------------------------------------------------------------------------
// parameter editor
// ---------------------------------------------------------------------------

fn draw_editor(f: &mut Frame, area: Rect, editor: &Editor) {
    let width = 74.min(area.width.saturating_sub(4));
    let height = 13.min(area.height.saturating_sub(2));
    let rect = Rect::new(
        area.x + (area.width.saturating_sub(width)) / 2,
        area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    );
    f.render_widget(Clear, rect);

    let (agents, a, b) = editor.population();
    let cells = editor.draft.cols * editor.draft.rows;
    let empty = cells.saturating_sub(agents);

    let mut lines: Vec<Line> = Vec::new();
    for (i, field) in Field::ALL.iter().enumerate() {
        let selected = i == editor.cursor;
        let label_style = if selected {
            Style::new().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(MUTED)
        };
        let mut spans = vec![
            Span::styled(if selected { "» " } else { "  " }, Style::new().fg(ACCENT)),
            Span::styled(format!("{:<14}", field.label()), label_style),
        ];
        match editor.meter(*field) {
            Some(value) => {
                let accent = match field {
                    Field::Occupancy => GROUP_A,
                    Field::ShareA => GROUP_B,
                    Field::Tolerance => ACCENT,
                    Field::Speed => AMBER,
                    _ => ACCENT,
                };
                let colour = if selected {
                    accent
                } else {
                    mix(Color::Rgb(12, 16, 24), accent, 0.55)
                };
                spans.extend(meter(value, 10, colour));
                spans.push(Span::raw(" "));
            }
            None => spans.push(Span::raw(" ".repeat(11))),
        }
        let value_style = if selected {
            Style::new().fg(TEXT).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(MUTED)
        };
        spans.push(Span::styled(
            format!("{:<26}", editor.value_text(*field)),
            value_style,
        ));
        lines.push(Line::from(spans));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("  population ", Style::new().fg(DIM)),
        Span::styled(format!("{agents} agents"), Style::new().fg(TEXT)),
        Span::styled("  ·  A ", Style::new().fg(MUTED)),
        Span::styled(
            format!("{a}"),
            Style::new().fg(GROUP_A).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  B ", Style::new().fg(MUTED)),
        Span::styled(
            format!("{b}"),
            Style::new().fg(GROUP_B).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  empty ", Style::new().fg(MUTED)),
        Span::styled(format!("{empty}"), Style::new().fg(DIM)),
    ]));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  ↑↓ move    ←→ change    type a number    enter apply    esc cancel",
        Style::new().fg(DIM),
    )));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ACCENT))
        .style(Style::new().bg(Color::Rgb(12, 16, 24)))
        .padding(ratatui::widgets::Padding::new(2, 2, 0, 0))
        .title(Line::from(vec![
            Span::styled(
                " PARAMETERS ",
                Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled("· simulation paused ", Style::new().fg(DIM)),
        ]));

    f.render_widget(Paragraph::new(lines).block(block), rect);
}

// ---------------------------------------------------------------------------
// header
// ---------------------------------------------------------------------------

fn draw_header(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::new().fg(DIM))
        .style(Style::new().bg(CANVAS));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let p = &app.model.params;
    let s = &app.model.stats;

    let title = Line::from(vec![
        Span::styled("◆ ", Style::new().fg(ACCENT)),
        Span::styled(
            "SCHELLING",
            Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("   a model of segregation", Style::new().fg(MUTED)),
    ]);

    let mut badges = vec![Span::styled("STEP ", Style::new().fg(MUTED))];
    badges.push(Span::styled(
        format!("{:04}", app.model.step),
        Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
    ));
    badges.push(Span::styled("   D ", Style::new().fg(MUTED)));
    badges.push(Span::styled(
        format!("{:.2}", s.dissimilarity),
        Style::new().fg(AMBER).add_modifier(Modifier::BOLD),
    ));
    badges.push(Span::raw("   "));
    if app.model.stats.unhappy == 0 && app.model.step > 0 {
        badges.push(Span::styled(
            "✓ SETTLED",
            Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
    } else if app.running {
        badges.push(Span::styled(
            "▶ RUNNING",
            Style::new().fg(GREEN).add_modifier(Modifier::BOLD),
        ));
    } else {
        badges.push(Span::styled(
            "■ PAUSED",
            Style::new().fg(AMBER).add_modifier(Modifier::BOLD),
        ));
    }

    let subtitle_left = Line::from(vec![
        Span::styled("lattice ", Style::new().fg(MUTED)),
        Span::styled(format!("{}×{}", p.cols, p.rows), Style::new().fg(TEXT)),
        Span::styled("  ·  moore ", Style::new().fg(MUTED)),
        Span::styled(format!("r={}", p.radius), Style::new().fg(TEXT)),
        Span::styled("  ·  occupancy ", Style::new().fg(MUTED)),
        Span::styled(
            format!("{:.0}%", p.occupancy * 100.0),
            Style::new().fg(TEXT),
        ),
        Span::styled("  ·  tolerance ", Style::new().fg(MUTED)),
        Span::styled(
            format!("{:.0}%", p.tolerance * 100.0),
            Style::new().fg(ACCENT),
        ),
        Span::styled("  ·  agents ", Style::new().fg(MUTED)),
        Span::styled(fmt_int(s.agents), Style::new().fg(TEXT)),
    ]);

    let subtitle_right = Line::from(vec![
        Span::styled("view ", Style::new().fg(MUTED)),
        Span::styled(
            app.view.name(),
            Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled("(v)", Style::new().fg(DIM)),
    ]);

    let lines = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(inner);
    if lines[0].height == 0 || lines[1].height == 0 {
        return;
    }

    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(30), Constraint::Length(34)])
        .split(lines[0]);
    f.render_widget(Paragraph::new(title), top[0]);
    f.render_widget(
        Paragraph::new(Line::from(badges)).alignment(Alignment::Right),
        top[1],
    );

    let bottom = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(30), Constraint::Length(18)])
        .split(lines[1]);
    f.render_widget(Paragraph::new(subtitle_left), bottom[0]);
    f.render_widget(
        Paragraph::new(subtitle_right).alignment(Alignment::Right),
        bottom[1],
    );
}

// ---------------------------------------------------------------------------
// lattice
// ---------------------------------------------------------------------------

#[derive(Default, Clone, Copy)]
struct Sample {
    a: usize,
    b: usize,
    empty: usize,
    unhappy: usize,
    occupied: usize,
    share_sum: f64,
}

/// The big panel shows the lattice, except in the frontier view where it shows
/// the tolerance → interface curve.
fn draw_lattice_or_chart(f: &mut Frame, area: Rect, app: &App) {
    if app.view == View::Frontier {
        draw_frontier(f, area, app);
    } else {
        draw_lattice(f, area, app);
    }
}

/// Plot the measured interface against the tolerance threshold, with the live
/// lattice's own position marked on the same axes.
fn draw_frontier(f: &mut Frame, area: Rect, app: &App) {
    let tolerance = app.model.params.tolerance;
    let live_edges = app.model.stats.boundary;

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(DIM))
        .style(Style::new().bg(CANVAS))
        .title(Line::from(vec![
            Span::styled(
                " INTERFACE FRONTIER ",
                Style::new().fg(MUTED).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("live {} edges at {:.0}%  ", fmt_int(live_edges), tolerance * 100.0),
                Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
        ]))
        .title_bottom(Line::from(vec![
            Span::styled(" ▪ ", Style::new().fg(ACCENT)),
            Span::styled("A↔B edges", Style::new().fg(MUTED)),
            Span::styled("   ▪ ", Style::new().fg(AMBER)),
            Span::styled("tolerance", Style::new().fg(MUTED)),
            Span::styled("   ▪ ", Style::new().fg(RED)),
            Span::styled("unsettled", Style::new().fg(MUTED)),
            Span::raw("   "),
        ]));

    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.width < 24 || inner.height < 7 {
        return;
    }

    let Some(sweep) = &app.sweep else {
        draw_sweep_progress(f, inner, app);
        return;
    };

    let y_max = sweep.peak().max(live_edges as f64) * 1.08;
    let curve: Vec<(f64, f64)> = sweep
        .points
        .iter()
        .map(|p| (p.tolerance * 100.0, p.boundary))
        .collect();
    let shaky: Vec<(f64, f64)> = sweep
        .points
        .iter()
        .filter(|p| p.unhappy > 0.02)
        .map(|p| (p.tolerance * 100.0, p.boundary))
        .collect();
    let guide = vec![(tolerance * 100.0, 0.0), (tolerance * 100.0, y_max)];
    let marker = vec![(tolerance * 100.0, live_edges as f64)];

    let mut datasets = vec![
        Dataset::default()
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(Style::new().fg(ACCENT))
            .data(&curve),
        Dataset::default()
            .marker(Marker::Dot)
            .graph_type(GraphType::Line)
            .style(Style::new().fg(AMBER))
            .data(&guide),
        Dataset::default()
            .marker(Marker::Dot)
            .graph_type(GraphType::Scatter)
            .style(Style::new().fg(GREEN).add_modifier(Modifier::BOLD))
            .data(&marker),
    ];
    if !shaky.is_empty() {
        datasets.push(
            Dataset::default()
                .marker(Marker::Dot)
                .graph_type(GraphType::Scatter)
                .style(Style::new().fg(RED))
                .data(&shaky),
        );
    }

    // ratatui places the middle label at the middle of the plot, whatever its
    // text says, so three labels here are 0, 45 and 90 per cent.
    let x_axis = Axis::default()
        .style(Style::new().fg(MUTED))
        .bounds([0.0, 90.0])
        .labels(vec![
            Line::styled("0", Style::new().fg(MUTED)),
            Line::styled("45", Style::new().fg(MUTED)),
            Line::styled("90", Style::new().fg(MUTED)),
        ]);

    let y_axis = Axis::default()
        .style(Style::new().fg(MUTED))
        .title(Span::styled("A↔B edges", Style::new().fg(DIM)))
        .bounds([0.0, y_max])
        .labels(vec![
            Line::styled("0", Style::new().fg(MUTED)),
            Line::styled(
                fmt_int((y_max / 2.0).round() as usize),
                Style::new().fg(MUTED),
            ),
            Line::styled(fmt_int(y_max.round() as usize), Style::new().fg(MUTED)),
        ]);

    let (chart_area, caption_area) = if inner.height >= 9 {
        (
            Rect {
                height: inner.height - 1,
                ..inner
            },
            Some(Rect {
                y: inner.y + inner.height - 1,
                height: 1,
                ..inner
            }),
        )
    } else {
        (inner, None)
    };

    f.render_widget(
        Chart::new(datasets).x_axis(x_axis).y_axis(y_axis),
        chart_area,
    );

    if let Some(caption) = caption_area {
        let modelled = sweep
            .nearest(tolerance)
            .map(|p| p.boundary.round() as usize)
            .unwrap_or(0);
        let unsettled = sweep.points.iter().any(|p| p.unhappy > 0.02);
        let line = if inner.width >= 78 {
            Line::from(vec![
                Span::styled(
                    format!(
                        " {} seeds × {} rounds on {}×{} ",
                        sweep.seeds, sweep.steps, sweep.cols, sweep.rows
                    ),
                    Style::new().fg(DIM),
                ),
                Span::styled("· ", Style::new().fg(DIM)),
                Span::styled(
                    format!("sweep ≈{} edges here", fmt_int(modelled)),
                    Style::new().fg(MUTED),
                ),
                Span::styled("  ·  ", Style::new().fg(DIM)),
                Span::styled(
                    if unsettled {
                        "red zone never settles"
                    } else {
                        "all settle"
                    },
                    Style::new().fg(MUTED),
                ),
                Span::styled("  ·  tolerance % →", Style::new().fg(DIM)),
            ])
        } else {
            Line::from(vec![
                Span::styled(
                    format!(" {} seeds × {} · ", sweep.seeds, sweep.steps),
                    Style::new().fg(DIM),
                ),
                Span::styled(
                    format!("≈{} edges", fmt_int(modelled)),
                    Style::new().fg(MUTED),
                ),
                Span::styled(" · tolerance % →", Style::new().fg(DIM)),
            ])
        };
        f.render_widget(Paragraph::new(line), caption);
    }
}

/// Shown while the worker thread still walks the thresholds.
fn draw_sweep_progress(f: &mut Frame, area: Rect, app: &App) {
    let (done, total) = app.sweep_progress;
    let ratio = if total == 0 {
        0.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0)
    };
    let width = 34usize.min(area.width.saturating_sub(8) as usize).max(8);
    let filled = ((ratio * width as f64).round() as usize).min(width);

    let lines = vec![
        Line::from(Span::styled(
            "measuring the interface frontier",
            Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("█".repeat(filled), Style::new().fg(ACCENT)),
            Span::styled("░".repeat(width - filled), Style::new().fg(DIM)),
            Span::styled(format!("  {:>3.0}%", ratio * 100.0), Style::new().fg(MUTED)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            format!("{done} of {total} lattices · every threshold gets a fresh 120-round run"),
            Style::new().fg(DIM),
        )),
    ];

    let pad = (area.height as usize).saturating_sub(lines.len()) / 2;
    let mut padded: Vec<Line> = Vec::with_capacity(lines.len() + pad);
    for _ in 0..pad {
        padded.push(Line::from(""));
    }
    padded.extend(lines);
    f.render_widget(
        Paragraph::new(padded).alignment(Alignment::Center),
        area,
    );
}

fn draw_lattice(f: &mut Frame, area: Rect, app: &App) {
    let p = &app.model.params;
    let legend = legend_line(app);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(DIM))
        .title(Line::from(vec![
            Span::styled(
                " NEIGHBOURHOOD ",
                Style::new().fg(MUTED).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("{}×{}  ", p.cols, p.rows), Style::new().fg(DIM)),
        ]))
        .title_bottom(legend)
        .style(Style::new().bg(CANVAS));

    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    // Fit the lattice into the panel without distorting it: prefer a crisp
    // 1:1 pixel mapping, otherwise sample it down while keeping the aspect.
    let aspect = p.cols as f64 / p.rows as f64;
    let avail_w = inner.width as f64;
    let avail_h = inner.height as f64 * 2.0;
    let (mut px_w, mut px_h) = if avail_w / avail_h > aspect {
        (avail_h * aspect, avail_h)
    } else {
        (avail_w, avail_w / aspect)
    };
    if px_w >= p.cols as f64 && px_h >= p.rows as f64 {
        px_w = p.cols as f64;
        px_h = p.rows as f64;
    }
    let px_w = (px_w.floor() as usize).clamp(1, inner.width as usize);
    let mut px_h = (px_h.floor() as usize).clamp(2, inner.height as usize * 2);
    px_h -= px_h % 2;

    let ox = (inner.width as usize).saturating_sub(px_w) / 2;
    let oy = (inner.height as usize * 2).saturating_sub(px_h) / 2 / 2;
    let char_rows = px_h / 2;

    let buf = f.buffer_mut();
    for cy in 0..char_rows {
        for cx in 0..px_w {
            let (gx0, gx1) = span(cx, px_w, p.cols);
            let (ty0, ty1) = span(2 * cy, px_h, p.rows);
            let (by0, by1) = span(2 * cy + 1, px_h, p.rows);
            let top = sample(app, gx0, gx1, ty0, ty1);
            let bottom = sample(app, gx0, gx1, by0, by1);
            let fg = pixel(app, top);
            let bg = pixel(app, bottom);
            let x = inner.x + (ox + cx) as u16;
            let y = inner.y + (oy + cy) as u16;
            if x >= inner.x + inner.width || y >= inner.y + inner.height {
                continue;
            }
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol("▀").set_fg(fg).set_bg(bg);
            }
        }
    }
}

/// Map one screen pixel onto a contiguous range of lattice cells.
/// The little key printed on the lattice panel's bottom border. Its meaning
/// changes with the view, so the legend does too.
fn legend_line(app: &App) -> Line<'static> {
    let swatch = |colour: Color, label: &str| -> Vec<Span<'static>> {
        vec![
            Span::styled("█ ", Style::new().fg(colour)),
            Span::styled(label.to_string(), Style::new().fg(MUTED)),
            Span::raw("   "),
        ]
    };
    let mut spans: Vec<Span> = Vec::new();
    match app.view {
        View::Blocks => {
            spans.extend(swatch(GROUP_A, "group A"));
            spans.extend(swatch(GROUP_B, "group B"));
        }
        View::Unhappy => {
            spans.extend(swatch(mix(CANVAS, GROUP_A, 0.45), "happy"));
            spans.extend(swatch(RED, "unhappy"));
        }
        View::Similarity => {
            spans.extend(swatch(RED, "lonely"));
            spans.extend(swatch(AMBER, "mixed"));
            spans.extend(swatch(GREEN, "surrounded"));
        }
        View::Frontier => {
            spans.extend(swatch(ACCENT, "sweep"));
            spans.extend(swatch(AMBER, "tolerance"));
            spans.extend(swatch(RED, "unsettled"));
        }
    }
    spans.push(Span::styled("▪ ", Style::new().fg(Color::Rgb(70, 84, 105))));
    spans.push(Span::styled("empty", Style::new().fg(MUTED)));
    spans.push(Span::raw("   "));
    if app.model.stats.unhappy == 0 && app.model.step > 0 {
        spans.push(Span::styled("✓ settled", Style::new().fg(GREEN)));
    } else {
        spans.push(Span::styled("… settling", Style::new().fg(AMBER)));
    }
    Line::from(spans)
}

fn span(i: usize, screen: usize, grid: usize) -> (usize, usize) {
    if screen == 0 || grid == 0 {
        return (0, 1);
    }
    let start = i * grid / screen;
    let end = ((i + 1) * grid / screen).max(start + 1).min(grid);
    (start.min(grid - 1), end)
}

fn sample(app: &App, x0: usize, x1: usize, y0: usize, y1: usize) -> Sample {
    let mut s = Sample::default();
    let tolerance = app.model.params.tolerance;
    for y in y0..y1.max(y0 + 1) {
        for x in x0..x1.max(x0 + 1) {
            match app.model.get(x, y) {
                Occupant::Empty => s.empty += 1,
                who => {
                    if who == Occupant::A {
                        s.a += 1;
                    } else {
                        s.b += 1;
                    }
                    s.occupied += 1;
                    let (na, nb) = app.model.neighbour_counts(x, y);
                    let total = na + nb;
                    let share = if total == 0 {
                        1.0
                    } else if who == Occupant::A {
                        na as f64 / total as f64
                    } else {
                        nb as f64 / total as f64
                    };
                    s.share_sum += share;
                    if share + 1e-9 < tolerance {
                        s.unhappy += 1;
                    }
                }
            }
        }
    }
    s
}

fn pixel(app: &App, s: Sample) -> Color {
    let total = s.a + s.b + s.empty;
    if total == 0 {
        return EMPTY_PX;
    }
    if s.empty * 2 >= total {
        return EMPTY_PX;
    }
    let group = if s.a >= s.b { Occupant::A } else { Occupant::B };
    match app.view {
        View::Blocks => group_color(group),
        View::Unhappy => {
            if s.unhappy * 2 >= s.occupied.max(1) {
                RED
            } else {
                mix(CANVAS, group_color(group), 0.45)
            }
        }
        View::Similarity => {
            let share = if s.occupied == 0 {
                0.5
            } else {
                s.share_sum / s.occupied as f64
            };
            // Stretch the interesting band of the scale: shares below ~15%
            // are rare, so the red end would otherwise go unused.
            heat(((share - 0.15) / 0.85).clamp(0.0, 1.0))
        }
        // The frontier view draws a chart here instead of a lattice.
        View::Frontier => group_color(group),
    }
}

fn group_color(who: Occupant) -> Color {
    match who {
        Occupant::A => GROUP_A,
        Occupant::B => GROUP_B,
        Occupant::Empty => EMPTY_PX,
    }
}

// ---------------------------------------------------------------------------
// sidebar
// ---------------------------------------------------------------------------

fn draw_sidebar(f: &mut Frame, area: Rect, app: &App) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(24),
            Constraint::Percentage(34),
            Constraint::Percentage(24),
            Constraint::Min(0),
        ])
        .split(area);

    draw_status(f, rows[0], app);
    draw_segregation(f, rows[1], app);
    draw_parameters(f, rows[2], app);
    draw_note(f, rows[3], app);
}

fn draw_note(f: &mut Frame, area: Rect, app: &App) {
    let block = panel("MODEL");
    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.height < 2 {
        return;
    }

    let tol = (app.model.params.tolerance * 100.0).round();
    let lines = vec![
        Line::from(vec![
            Span::styled(" · ", Style::new().fg(ACCENT)),
            Span::styled(
                format!("happy when >={tol:.0}% of neighbours match"),
                Style::new().fg(MUTED),
            ),
        ]),
        Line::from(vec![
            Span::styled(" · ", Style::new().fg(ACCENT)),
            Span::styled("else move to a random empty cell", Style::new().fg(MUTED)),
        ]),
        Line::from(vec![
            Span::styled(" · ", Style::new().fg(ACCENT)),
            Span::styled(
                "nobody asks for segregation",
                Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
        ]),
    ];
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn draw_status(f: &mut Frame, area: Rect, app: &App) {
    let s = &app.model.stats;
    let block = panel("STATUS");
    let inner = block.inner(area);
    f.render_widget(block, area);

    let lines = vec![
        kv(
            "interface",
            format!("{} edges", fmt_int(s.boundary)),
            ACCENT,
        ),
        kv(
            "agents",
            format!(
                "{}  ({:.0}%)",
                fmt_int(s.agents),
                100.0 * s.agents as f64 / app.model.params.cells() as f64
            ),
            TEXT,
        ),
        kv(
            "happy",
            format!("{}  ({:.1}%)", fmt_int(s.happy()), s.happy_share() * 100.0),
            GREEN,
        ),
        kv(
            "unhappy",
            format!(
                "{}  ({:.1}%)",
                fmt_int(s.unhappy),
                s.unhappy_share() * 100.0
            ),
            if s.unhappy > 0 { RED } else { MUTED },
        ),
        kv(
            "relocations",
            format!(
                "{} / round · {:.1}× total",
                s.moves,
                app.model.moved_fraction()
            ),
            MUTED,
        ),
        composition_line(s),
    ];

    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_segregation(f: &mut Frame, area: Rect, app: &App) {
    let s = &app.model.stats;
    let block = panel("SEGREGATION");
    let inner = block.inner(area);
    f.render_widget(block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(inner);
    if rows[3].height == 0 {
        return;
    }

    let share = s.like_neighbour.clamp(0.0, 1.0);
    let gauge = Gauge::default()
        .gauge_style(
            Style::new()
                .fg(Color::Rgb(13, 148, 136))
                .bg(Color::Rgb(26, 34, 46))
                .add_modifier(Modifier::BOLD),
        )
        .ratio(share)
        .label(Span::styled(
            format!("like-neighbour  {:.0}%", share * 100.0),
            Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
        ));
    f.render_widget(gauge, rows[0]);

    let dist = Line::from(vec![
        Span::styled(" dissimilarity ", Style::new().fg(MUTED)),
        Span::styled(
            format!("{:.3}", s.dissimilarity),
            Style::new().fg(AMBER).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  spatial unevenness", Style::new().fg(DIM)),
    ]);
    f.render_widget(Paragraph::new(dist), rows[1]);

    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " distribution of like-neighbour share",
            Style::new().fg(DIM),
        ))),
        rows[2],
    );

    // Vertical histogram of the agents' local like-neighbour shares. The
    // interesting shape is the two humps: comfortable islands, and a thin
    // unhappy tail while the lattice is still settling.
    const BARS: usize = 4;
    let bins = s.share_bins;
    let peak = bins.iter().copied().max().unwrap_or(1).max(1) as f64;
    let mut lines: Vec<Line> = Vec::new();
    for row in (0..BARS).rev() {
        let mut spans: Vec<Span> = vec![Span::styled(" ", Style::new())];
        for (i, &count) in bins.iter().enumerate() {
            let height = (count as f64 / peak * BARS as f64).round() as usize;
            let colour = heat((i as f64 + 0.5) / 10.0);
            let cell = if height > row { "███ " } else { "    " };
            spans.push(Span::styled(cell, Style::new().fg(colour)));
        }
        lines.push(Line::from(spans));
    }
    let mut baseline: Vec<Span> = vec![Span::styled(" ", Style::new())];
    for _ in &bins {
        baseline.push(Span::styled(
            "────",
            Style::new().fg(Color::Rgb(36, 46, 62)),
        ));
    }
    lines.push(Line::from(baseline));
    f.render_widget(Paragraph::new(lines), rows[3]);

    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " 0%     25%      50%      75%    100%",
            Style::new().fg(DIM),
        ))),
        rows[4],
    );
}

fn draw_parameters(f: &mut Frame, area: Rect, app: &App) {
    let p = &app.model.params;
    let block = panel("PARAMETERS");
    let inner = block.inner(area);
    f.render_widget(block, area);

    let lines = vec![
        meter_line(
            "tolerance",
            p.tolerance,
            ACCENT,
            format!("{:>3.0}%", p.tolerance * 100.0),
            "+/-",
        ),
        meter_line(
            "density",
            p.occupancy,
            GROUP_A,
            format!("{:>3.0}%", p.occupancy * 100.0),
            "d/D",
        ),
        meter_line(
            "group A",
            p.share_a,
            GROUP_B,
            format!("{:>3.0}%", p.share_a * 100.0),
            "e",
        ),
        Line::from(vec![
            Span::styled(" radius    ", Style::new().fg(MUTED)),
            Span::styled(
                format!("{}  ", p.radius),
                Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if p.radius == 1 {
                    "Moore · 8"
                } else {
                    "wider Moore"
                },
                Style::new().fg(DIM),
            ),
        ]),
        meter_line(
            "speed",
            (app.speed / 240.0).clamp(0.0, 1.0),
            AMBER,
            format!("{:>3.0}/s", app.speed),
            "[ ]",
        ),
        Line::from(Span::styled(
            " e  edit parameters  ·  ?  help",
            Style::new().fg(DIM),
        )),
    ];

    f.render_widget(Paragraph::new(lines), inner);
}

fn meter_line(label: &str, value: f64, color: Color, text: String, hint: &str) -> Line<'static> {
    let mut spans = vec![Span::styled(
        format!(" {:<10}", label),
        Style::new().fg(MUTED),
    )];
    spans.extend(meter(value, 10, color));
    spans.push(Span::styled(
        format!(" {:<6}", text),
        Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::styled(format!(" {:<5}", hint), Style::new().fg(DIM)));
    Line::from(spans)
}

fn meter(value: f64, width: usize, color: Color) -> Vec<Span<'static>> {
    let filled = ((value.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    vec![
        Span::styled("█".repeat(filled), Style::new().fg(color)),
        Span::styled(
            "░".repeat(width - filled),
            Style::new().fg(Color::Rgb(30, 40, 54)),
        ),
    ]
}

// ---------------------------------------------------------------------------
// timeline
// ---------------------------------------------------------------------------

fn draw_timeline(f: &mut Frame, area: Rect, app: &App) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
        .split(area);

    let like_block = panel_with_value(
        "LIKE-NEIGHBOUR OVER TIME",
        format!("{:.0}% ", app.model.stats.like_neighbour * 100.0),
        ACCENT,
    );
    let inner = like_block.inner(cols[0]);
    f.render_widget(like_block, cols[0]);
    let spark = Sparkline::default()
        .data(&app.model.like_hist)
        .max(1000)
        .style(Style::new().fg(ACCENT));
    f.render_widget(spark, inner);

    let dissim_block = panel_with_value(
        "DISSIMILARITY",
        format!("{:.2} ", app.model.stats.dissimilarity),
        AMBER,
    );
    let inner = dissim_block.inner(cols[1]);
    f.render_widget(dissim_block, cols[1]);
    let spark = Sparkline::default()
        .data(&app.model.dissim_hist)
        .max(1000)
        .style(Style::new().fg(AMBER));
    f.render_widget(spark, inner);
}

// ---------------------------------------------------------------------------
// footer
// ---------------------------------------------------------------------------

fn draw_footer(f: &mut Frame, area: Rect, app: &App) {
    let now = std::time::Instant::now();
    let keys: [(&str, &str); 10] = [
        ("space", "run"),
        ("s", "step"),
        ("e", "params"),
        ("r", "seed"),
        ("R", "replay"),
        ("+ −", "tolerance"),
        ("d D", "density"),
        ("[ ]", "speed"),
        ("v", "view"),
        ("?", "help"),
    ];

    let mut spans: Vec<Span> = Vec::new();
    for (i, (key, label)) in keys.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(
                "  ·  ",
                Style::new().fg(Color::Rgb(38, 46, 60)),
            ));
        }
        spans.push(Span::styled(
            format!(" {key} "),
            Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(*label, Style::new().fg(MUTED)));
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);
    f.render_widget(Paragraph::new(Line::from(spans)), rows[0]);

    let right = match app.flash_message(now) {
        Some(message) => Line::from(Span::styled(
            format!("{message} "),
            Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        None => {
            if app.running {
                Line::from(Span::styled(
                    "press space to pause, s to single-step ",
                    Style::new().fg(DIM),
                ))
            } else {
                Line::from(Span::styled(
                    "paused — space to resume, s to single-step ",
                    Style::new().fg(AMBER),
                ))
            }
        }
    };
    f.render_widget(Paragraph::new(right).alignment(Alignment::Right), rows[1]);
}

// ---------------------------------------------------------------------------
// overlays
// ---------------------------------------------------------------------------

fn draw_too_small(f: &mut Frame, area: Rect) {
    f.render_widget(
        Paragraph::new(too_small_text()).alignment(Alignment::Center),
        area,
    );
}

fn too_small_text() -> Vec<Line<'static>> {
    vec![
        Line::from(""),
        Line::from(Span::styled(
            "the terminal is a little too small",
            Style::new().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "resize to at least 92 × 32, or press q to quit",
            Style::new().fg(MUTED),
        )),
    ]
}

fn draw_help(f: &mut Frame, area: Rect) {
    let width = 72.min(area.width.saturating_sub(4));
    let height = 30.min(area.height.saturating_sub(2));
    let rect = Rect::new(
        area.x + (area.width.saturating_sub(width)) / 2,
        area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    );

    f.render_widget(Clear, rect);

    let intro = Style::new().fg(MUTED);
    let head = Style::new().fg(ACCENT).add_modifier(Modifier::BOLD);
    let key = Style::new().fg(TEXT).add_modifier(Modifier::BOLD);

    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        "one preference, one outcome",
        head,
    )));
    lines.push(Line::from(""));
    for text in [
        "Every cell holds a member of group A, of group B, or nothing at all.",
        "An agent is happy when at least the tolerance share of its Moore",
        "neighbours belongs to its own group. Unhappy agents move to a random",
        "empty cell, one relocation per round.",
        "",
        "Nobody wants to live apart: the threshold is tiny compared to the",
        "segregation that appears. That gap is the surprise of the model.",
        "",
        "The interface is the border the groups share: how many grid",
        "edges have A on one side and B on the other. Key 4 plots it",
        "against the tolerance, and shows where settling stops.",
    ] {
        lines.push(Line::from(Span::styled(text, intro)));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("space", key),
        Span::styled(" run / pause      ", intro),
        Span::styled("s", key),
        Span::styled(" single step", intro),
    ]));
    lines.push(Line::from(vec![
        Span::styled("e", key),
        Span::styled(" edit every parameter  ", intro),
        Span::styled("v", key),
        Span::styled(" cycle view", intro),
    ]));
    lines.push(Line::from(vec![
        Span::styled("+ / -", key),
        Span::styled(" tolerance 5%     ", intro),
        Span::styled("d / D", key),
        Span::styled(" occupancy 5%", intro),
    ]));
    lines.push(Line::from(vec![
        Span::styled("r", key),
        Span::styled(" fresh layout     ", intro),
        Span::styled("R", key),
        Span::styled(" replay same seed", intro),
    ]));
    lines.push(Line::from(vec![
        Span::styled("[ / ]", key),
        Span::styled(" speed            ", intro),
        Span::styled("1–4", key),
        Span::styled(" pick a view", intro),
    ]));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "press ? or esc to close",
        Style::new().fg(DIM),
    )));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ACCENT))
        .style(Style::new().bg(Color::Rgb(12, 16, 24)))
        .title(Line::from(Span::styled(
            " HELP ",
            Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
        )))
        .padding(ratatui::widgets::Padding::new(2, 2, 1, 1));

    f.render_widget(
        Paragraph::new(lines).block(block).wrap(Wrap { trim: true }),
        rect,
    );
}

// ---------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------

fn panel(title: &str) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(DIM))
        .style(Style::new().bg(PANEL_BG))
        .title(Line::from(Span::styled(
            format!(" {title} "),
            Style::new().fg(MUTED).add_modifier(Modifier::BOLD),
        )))
}

fn panel_with_value(title: &str, value: String, color: Color) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(DIM))
        .style(Style::new().bg(PANEL_BG))
        .title(Line::from(vec![
            Span::styled(format!(" {title} "), Style::new().fg(MUTED)),
            Span::styled(value, Style::new().fg(color).add_modifier(Modifier::BOLD)),
        ]))
}

fn composition_line(s: &crate::model::Stats) -> Line<'static> {
    Line::from(vec![
        Span::styled(" ", Style::new()),
        Span::styled("A ", Style::new().fg(GROUP_A).add_modifier(Modifier::BOLD)),
        Span::styled(
            format!("{} ({:.0}%)  ", fmt_int(s.a), share_of(s.a, s)),
            Style::new().fg(GROUP_A),
        ),
        Span::styled("B ", Style::new().fg(GROUP_B).add_modifier(Modifier::BOLD)),
        Span::styled(
            format!("{} ({:.0}%)", fmt_int(s.b), share_of(s.b, s)),
            Style::new().fg(GROUP_B),
        ),
    ])
}

fn share_of(part: usize, s: &crate::model::Stats) -> f64 {
    let total = s.a + s.b + s.empty;
    if total == 0 {
        0.0
    } else {
        part as f64 / total as f64 * 100.0
    }
}

fn kv(label: &str, value: String, color: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!(" {:<12}", label), Style::new().fg(MUTED)),
        Span::styled(value, Style::new().fg(color).add_modifier(Modifier::BOLD)),
    ])
}

pub fn fmt_int(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn rgb(color: Color) -> (u8, u8, u8) {
    match color {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => (255, 255, 255),
    }
}

fn mix(from: Color, to: Color, t: f64) -> Color {
    let (r1, g1, b1) = rgb(from);
    let (r2, g2, b2) = rgb(to);
    let t = t.clamp(0.0, 1.0);
    Color::Rgb(
        (r1 as f64 + (r2 as f64 - r1 as f64) * t).round() as u8,
        (g1 as f64 + (g2 as f64 - g1 as f64) * t).round() as u8,
        (b1 as f64 + (b2 as f64 - b1 as f64) * t).round() as u8,
    )
}

fn heat(share: f64) -> Color {
    let share = share.clamp(0.0, 1.0);
    if share < 0.5 {
        mix(RED, AMBER, share / 0.5)
    } else {
        mix(AMBER, GREEN, (share - 0.5) / 0.5)
    }
}
