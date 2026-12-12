//! Paints the whole screen onto a Canvas. No PipeWire here: everything
//! comes from the App, so the screen can be drawn in tests.

use super::canvas::{Canvas, K, Spot};
use super::{App, Dialog, Focus, RouteLine, Row, feeds_pair, route_lines};
use crate::graph::{self, Dir, Graph, Node, Side};
use crate::setup::{Listen, MatchBy, Mix, MixKind, Sides, Source};

mod details;
mod dialogs;
mod footer;
#[cfg(test)]
mod look;
mod panels;
#[cfg(test)]
mod tests;

use details::*;
use dialogs::*;
use footer::*;
use panels::*;

pub const MIN_W: u16 = 70;
pub const MIN_H: u16 = 20;
const WIDE: u16 = 110;
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Where each column sits.
struct Lay {
    w: i32,
    h: i32,
    wide: bool,
    /// Sources column start and width.
    sx: i32,
    sw: i32,
    /// Channel boxes start; the box is mx - cx - 1 wide.
    cx: i32,
    /// Listen on column start and width.
    mx: i32,
    mw: i32,
    /// Column headings row, and the first body row.
    hy: i32,
    top: i32,
    /// Last body row.
    bottom: i32,
}

impl Lay {
    fn new(w: u16, h: u16) -> Lay {
        let (w, h) = (w as i32, h as i32);
        if w >= WIDE as i32 {
            let extra = w - 116;
            let sw = 40 + extra / 2;
            let cx = 23 + sw + 2;
            let mx = cx + 18;
            Lay {
                w,
                h,
                wide: true,
                sx: 23,
                sw,
                cx,
                mx,
                mw: w - mx - 2,
                hy: 1,
                top: 3,
                bottom: h - 5,
            }
        } else {
            let extra = w - 80;
            let sw = 34 + extra / 2;
            let cx = 2 + sw + 2;
            let mx = cx + 13;
            Lay {
                w,
                h,
                wide: false,
                sx: 2,
                sw,
                cx,
                mx,
                mw: w - mx - 2,
                hy: 3,
                top: 5,
                bottom: h - 5,
            }
        }
    }
}

/// A meter bar character for a peak level (0..1), on a -60..0 dB scale.
pub fn bar(level: f32) -> char {
    if level <= 0.001 {
        return BARS[0];
    }
    let db = 20.0 * level.log10();
    let f = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    BARS[(f * 7.0).round() as usize]
}

fn meter_text(app: &App, name: &str, len: usize) -> Option<String> {
    let h = app.levels.get(name)?;
    let mut s: String = h
        .iter()
        .rev()
        .take(len)
        .map(|v| bar(*v))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    while s.chars().count() < len {
        s.insert(0, BARS[0]);
    }
    Some(s)
}

/// Writes `1 2 · 3 4` with each number in its channel's colour.
fn put_route(c: &mut Canvas, x: i32, y: i32, text: &str, max: i32, dim: bool) {
    let mut cx = x;
    for tok in text.split(' ') {
        if cx - x >= max {
            break;
        }
        let k = match tok.parse::<u8>() {
            Ok(n) if !dim => K::Ch(n),
            _ => K::Dim,
        };
        if cx > x {
            cx += c.put(cx, y, " ", K::Plain);
        }
        cx += c.put_fit(cx, y, tok, max - (cx - x), k);
    }
}

/// "1 file", "4 files".
pub fn plural_files(n: usize) -> String {
    plural(n, "file", "files")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// "1 2 and 3 4", from what a Listen on row hears.
pub fn hears_text(l: &Listen) -> String {
    let mut chans: Vec<u8> = l
        .strip
        .left
        .iter()
        .chain(l.strip.right.iter())
        .copied()
        .collect();
    chans.sort();
    chans.dedup();
    if chans.is_empty() {
        return "nothing".into();
    }
    let mut parts = vec![];
    let mut i = 0;
    while i < chans.len() {
        let c = chans[i];
        if c % 2 == 1
            && l.strip.left.contains(&c)
            && l.strip.right.contains(&(c + 1))
            && chans.get(i + 1) == Some(&(c + 1))
        {
            parts.push(format!("{} {}", c, c + 1));
            i += 2;
        } else {
            parts.push(c.to_string());
            i += 1;
        }
    }
    match parts.len() {
        1 => parts[0].clone(),
        _ => {
            let last = parts.pop().unwrap();
            format!("{} and {last}", parts.join(", "))
        }
    }
}

fn channel_word(ch: &str) -> String {
    match ch {
        "FL" => "front left".into(),
        "FR" => "front right".into(),
        "MONO" => "mono".into(),
        "RL" => "rear left".into(),
        "RR" => "rear right".into(),
        "FC" => "center".into(),
        "LFE" => "bass".into(),
        "" => "port".into(),
        o => o.to_lowercase(),
    }
}

/// How many sources (that are on) feed either channel of a pair.
fn pair_sources(m: &Mix, pair: u8) -> usize {
    let (a, b) = (pair * 2 - 1, pair * 2);
    m.sources
        .iter()
        .filter(|s| {
            s.strip.on
                && (s
                    .strip
                    .left
                    .iter()
                    .chain(s.strip.right.iter())
                    .any(|c| *c == a || *c == b))
        })
        .count()
}

fn source_nodes<'a>(g: &'a Graph, s: &Source) -> Vec<&'a Node> {
    g.matches(s.by, &s.match_name)
}

/// The first selected row of a column, or None when the column isn't focused.
fn sel(app: &App, f: Focus) -> Option<usize> {
    (app.focus == f && app.dialog.is_none()).then(|| app.row(f))
}

pub fn draw(app: &App, w: u16, h: u16) -> Canvas {
    let mut c = Canvas::new(w, h);
    if w < MIN_W || h < MIN_H {
        let msg = format!("Make this window a bit bigger: at least {MIN_W} × {MIN_H}.");
        let y = h as i32 / 2;
        c.put_fit(1, y, &msg, w as i32 - 2, K::Plain);
        c.put_fit(1, y + 1, "q closes Tsunagi.", w as i32 - 2, K::Dim);
        return c;
    }
    let l = Lay::new(w, h);
    frame(&mut c, app, &l);
    if l.wide {
        mixes_panel(&mut c, app, &l);
    } else {
        mix_tabs(&mut c, app, &l);
    }
    if let Some(m) = app.current() {
        headings(&mut c, app, &l);
        if app.details && l.wide {
            details(&mut c, app, &l, m);
        } else {
            let end = sources(&mut c, app, &l, m);
            channels(&mut c, app, &l, m);
            listen(&mut c, app, &l, m);
            if m.kind == MixKind::Mic {
                mic_summary(&mut c, app, &l, m, end + 1);
            }
            if app.details {
                c.put_fit(
                    l.sx,
                    l.bottom,
                    "Make the window wider to see the wires.",
                    l.sw + 20,
                    K::Dim,
                );
            }
        }
    } else {
        let y = l.top + 1;
        let x = if l.wide { l.sx + 2 } else { 3 };
        c.put(x, y, "No mixes yet.", K::Title);
        c.put(
            x,
            y + 2,
            "A mix is a new sound device that apps can pick. You choose what",
            K::Plain,
        );
        c.put(x, y + 3, "goes in it and where you hear it.", K::Plain);
        let n = c.put(x, y + 5, "Press ", K::Plain);
        let n2 = c.put(x + n, y + 5, "n", K::Key);
        c.put(x + n + n2, y + 5, " to make one.", K::Plain);
    }
    footer(&mut c, app, &l);
    if let Some(d) = &app.dialog {
        dialog(&mut c, app, &l, d);
    }
    c.resolve();
    c.highlight(app.setup.settings.highlight);
    c
}

/// The name on the top border, with the version it was built from.
pub const TITLE: &str = concat!("Tsunagi patchbay (v", env!("CARGO_PKG_VERSION"), ")");

fn frame(c: &mut Canvas, app: &App, l: &Lay) {
    let (w, h) = (l.w, l.h);
    c.frame(0, 0, w, h, "", K::Dim);
    // Header: name, mix, and whether the setup is saved.
    let mut x = 2;
    x += c.put(x, 0, &format!(" {TITLE} "), K::Title);
    // " ● REC 12:04 " sits left of "● setup saved" while recording.
    let rec = app
        .rec
        .as_ref()
        .map(|r| format!(" ● REC {} ", crate::record::clock(r.secs)));
    let rec_w = rec.as_ref().map_or(0, |t| t.chars().count() as i32);
    if let Some(m) = app.current() {
        x += c.put(x, 0, "─", K::Dim);
        let kind = if m.kind == MixKind::Mic {
            "· mic "
        } else {
            "· output "
        };
        let off = if m.on { "" } else { "(off) " };
        // Leave room for the kind, (off) and "● setup saved" on the right.
        let room = w - x - 18 - rec_w - (kind.chars().count() + off.chars().count()) as i32;
        let mut n = c.put_fit(x, 0, &format!(" {} ", m.name), room, K::Plain);
        n += c.put(x + n, 0, kind, K::Dim);
        c.put(x + n, 0, off, K::Dim);
    }
    let (txt, k) = match &app.saved {
        Ok(()) => (" ● setup saved ", K::On),
        Err(_) => (" ● not saved ", K::Bad),
    };
    let sx = w - 2 - txt.chars().count() as i32;
    c.put(sx, 0, txt, k);
    if let Some(t) = rec {
        c.put(sx - rec_w, 0, &t, K::Bad);
    }
    // Separators.
    let split = if l.wide { 22 } else { -1 };
    let sep = |c: &mut Canvas, y: i32, joint: &str| {
        c.put(0, y, &format!("├{}┤", "─".repeat(w as usize - 2)), K::Dim);
        if split > 0 {
            c.put(split, y, joint, K::Dim);
        }
    };
    sep(c, 2, "┬");
    sep(c, h - 4, "┴");
    if l.wide {
        for y in 3..h - 4 {
            c.put(split, y, "│", K::Dim);
        }
    }
}
