//! Paints the whole screen onto a Canvas. No PipeWire here: everything
//! comes from the App, so the screen can be drawn in tests.

use super::canvas::{Bg, Canvas, K};
use super::{App, Dialog, Focus, Row, TEMPLATES};
use crate::graph::{self, Dir, Graph, Node, Side};
use crate::setup::{Listen, MatchBy, Mix, MixKind, Sides, Source};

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
        headings(&mut c, app, &l, m);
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
    if let Some(m) = app.current() {
        x += c.put(x, 0, "─", K::Dim);
        let n = c.put_fit(x, 0, &format!(" {} ", m.name), w - x - 26, K::Plain);
        if !m.on {
            c.put(x + n, 0, "(off) ", K::Dim);
        }
    }
    let (txt, k) = match &app.saved {
        Ok(()) => (" ● setup saved ", K::On),
        Err(_) => (" ● not saved ", K::Bad),
    };
    c.put(w - 2 - txt.chars().count() as i32, 0, txt, k);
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

fn mixes_panel(c: &mut Canvas, app: &App, l: &Lay) {
    c.put(
        2,
        1,
        "MIXES",
        if app.focus == Focus::Mixes {
            K::Title
        } else {
            K::Head
        },
    );
    let s = sel(app, Focus::Mixes);
    let mut y = l.top;
    for (i, m) in app.setup.mixes.iter().enumerate() {
        if s == Some(i) {
            c.bg(1, y, 21, Bg::Sel);
        }
        if i == app.mix {
            c.put(2, y, "▸", K::Key);
        }
        c.put(
            4,
            y,
            if m.on { "●" } else { "○" },
            if m.on { K::On } else { K::Dim },
        );
        c.put_fit(6, y, &m.name, 12, if m.on { K::Plain } else { K::Dim });
        if m.on
            && let Some(t) = meter_text(app, &graph::meter_name(m), 3)
        {
            c.put(18, y, &t, K::On);
        }
        y += 1;
    }
    y += 1;
    if s == Some(app.setup.mixes.len()) {
        c.bg(1, y, 21, Bg::Sel);
    }
    c.put(2, y, "+ new mix  ", K::Dim);
    c.put(13, y, "n", K::Key);
    if app.details
        && let Some(m) = app.current()
    {
        mix_details(c, app, m, y + 2, l.bottom);
    }
}

fn mix_details(c: &mut Canvas, app: &App, m: &Mix, mut y: i32, bottom: i32) {
    let line = |c: &mut Canvas, y: &mut i32, s: &str, k: K| {
        if *y <= bottom {
            c.put_fit(2, *y, s, 20, k);
        }
        *y += 1;
    };
    line(c, &mut y, &format!("── {} ──", m.name), K::Title);
    line(c, &mut y, "pipewire name", K::Dim);
    line(c, &mut y, &m.node_name(), K::Plain);
    y += 1;
    line(c, &mut y, "apps see it as", K::Dim);
    line(
        c,
        &mut y,
        if m.kind == MixKind::Mic {
            "a mic"
        } else {
            "an output"
        },
        K::Plain,
    );
    y += 1;
    line(c, &mut y, &format!("channels   {}", m.channels()), K::Plain);
    line(c, &mut y, &format!("volume     {}%", m.volume), K::Plain);
    line(
        c,
        &mut y,
        &format!(
            "Separate tracks: {}",
            if m.separate_tracks { "on" } else { "off" }
        ),
        K::Plain,
    );
    let live = app.snap.graph.node_by_name(&m.node_name()).is_some();
    line(
        c,
        &mut y,
        if live {
            "live now"
        } else if m.on {
            "starting"
        } else {
            "off"
        },
        if live { K::On } else { K::Dim },
    );
    y += 1;
    if y <= bottom {
        c.put(2, y, "t", K::Key);
        c.put(5, y, "tracks", K::Dim);
    }
    y += 1;
    if y <= bottom {
        c.put(2, y, "i", K::Key);
        c.put(5, y, "hide details", K::Dim);
    }
}

fn mix_tabs(c: &mut Canvas, app: &App, l: &Lay) {
    let mut x = 2;
    let s = sel(app, Focus::Mixes);
    for (i, m) in app.setup.mixes.iter().enumerate() {
        let start = x;
        if i == app.mix {
            c.put(x, 1, "▸", K::Key);
        }
        x += 2;
        x += c.put(
            x,
            1,
            if m.on { "●" } else { "○" },
            if m.on { K::On } else { K::Dim },
        );
        x += 1;
        x += c.put_fit(x, 1, &m.name, 14, if m.on { K::Plain } else { K::Dim });
        if m.on
            && let Some(t) = meter_text(app, &graph::meter_name(m), 3)
        {
            x += 1;
            x += c.put(x, 1, &t, K::On);
        }
        if s == Some(i) {
            c.bg(start, 1, x - start, Bg::Sel);
        }
        x += 4;
        if x > l.w - 14 {
            break;
        }
    }
    let start = x;
    x += c.put(x, 1, "+ new  ", K::Dim);
    x += c.put(x, 1, "n", K::Key);
    if s == Some(app.setup.mixes.len()) {
        c.bg(start, 1, x - start, Bg::Sel);
    }
}

fn headings(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) {
    let k = |f: Focus| if app.focus == f { K::Title } else { K::Head };
    let x0 = l.sx + 1;
    c.put(
        x0,
        l.hy,
        if m.kind == MixKind::Mic {
            "GOES INTO THE MIC"
        } else {
            "SOURCES"
        },
        k(Focus::Sources),
    );
    if !(app.details && l.wide) {
        c.put(l.cx, l.hy, "CHANNELS", k(Focus::Channels));
        c.put(l.mx + 1, l.hy, "LISTEN ON", k(Focus::Listen));
    } else {
        c.put(l.cx + 2, l.hy, "CHANNELS", k(Focus::Channels));
        c.put(l.mx + 5, l.hy, "LISTEN ON", k(Focus::Listen));
    }
}

/// Columns inside a source row.
struct SrcCols {
    name: i32,
    name_w: i32,
    meter: Option<i32>,
    vol: i32,
    arrow: i32,
    route_w: i32,
}

/// Source columns. The route column is only as wide as the longest route,
/// so names get the rest.
fn src_cols(l: &Lay, m: &Mix) -> SrcCols {
    let route_w = m
        .sources
        .iter()
        .map(|s| s.strip.route_text().chars().count() as i32)
        .max()
        .unwrap_or(0)
        .clamp(3, 14);
    let arrow = l.sx + l.sw - route_w - 2;
    let vol = arrow - 5;
    let meter = l.wide.then_some(vol - 6);
    let name = l.sx + 6;
    let name_w = meter.unwrap_or(vol) - 1 - name;
    SrcCols {
        name,
        name_w,
        meter,
        vol,
        arrow,
        route_w,
    }
}

/// Draws the Sources column; returns the last row used.
fn sources(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) -> i32 {
    let k = src_cols(l, m);
    let mut y = l.top;
    let dim_all = !m.on;
    if m.kind == MixKind::Output {
        let apps = app
            .snap
            .graph
            .apps_sent_here(&m.node_name(), &app.snap.ours);
        c.put(
            k.name,
            y,
            "Apps sent here",
            if apps.is_empty() { K::Dim } else { K::Plain },
        );
        c.put(k.arrow, y, "→", K::Dim);
        put_route(
            c,
            k.arrow + 2,
            y,
            "1 2",
            k.route_w,
            apps.is_empty() || dim_all,
        );
        let names: Vec<&str> = apps.iter().map(|n| n.label()).collect();
        let t = if names.is_empty() {
            "none right now".to_string()
        } else {
            names.join(", ")
        };
        c.put_fit(k.name, y + 1, &t, l.sw - 8, K::Dim);
        y += 3;
    }
    let s = sel(app, Focus::Sources);
    let rows = app.source_rows();
    for (ri, r) in rows.iter().enumerate() {
        if y > l.bottom {
            break;
        }
        let selected = s == Some(ri);
        match *r {
            Row::Item(i) => {
                let src = &m.sources[i];
                if selected {
                    c.bg(l.sx, y, l.sw + 1, Bg::Sel);
                }
                source_line(c, app, l, &k, m, i, src, y);
                if dim_all || !src.strip.on {
                    c.dim(l.sx, y, l.sw + 1);
                }
                y += 1;
                if app.open_source != Some(i) {
                    y += 1;
                }
            }
            Row::Side(i, right) => {
                let src = &m.sources[i];
                if selected {
                    c.bg(l.sx, y, l.sw + 1, Bg::Sel);
                }
                c.put(
                    k.name + 2,
                    y,
                    if right { "right" } else { "left" },
                    K::Plain,
                );
                c.put(k.arrow, y, "→", K::Dim);
                let side = if right {
                    &src.strip.right
                } else {
                    &src.strip.left
                };
                let t = if side.is_empty() {
                    "nothing".to_string()
                } else {
                    side.iter()
                        .map(|c| c.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                put_route(c, k.arrow + 2, y, &t, k.route_w, dim_all || !src.strip.on);
                y += 1;
                if right {
                    y += 1;
                }
            }
            Row::Level(i) => {
                let src = &m.sources[i];
                if selected {
                    c.bg(l.sx, y, l.sw + 1, Bg::Sel);
                }
                let w = l.sx + l.sw - k.name;
                level_line(
                    c,
                    k.name,
                    y,
                    w,
                    src.strip.volume,
                    src.strip.mute,
                    src.strip.on,
                );
                y += 1;
            }
            Row::Balance(i) => {
                if selected {
                    c.bg(l.sx, y, l.sw + 1, Bg::Sel);
                }
                let w = l.sx + l.sw - k.name;
                balance_line(c, k.name, y, w, m.sources[i].strip.balance);
                y += 1;
            }
            Row::Add => {
                if selected {
                    c.bg(l.sx, y, l.sw + 1, Bg::Sel);
                }
                let n = c.put(l.sx + 2, y, "+ add source  ", K::Dim);
                c.put(l.sx + 2 + n, y, "a", K::Key);
                y += 1;
            }
        }
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn source_line(
    c: &mut Canvas,
    app: &App,
    l: &Lay,
    k: &SrcCols,
    m: &Mix,
    i: usize,
    src: &Source,
    y: i32,
) {
    c.put(
        l.sx,
        y,
        if src.strip.on { "[on]" } else { "[off]" },
        if src.strip.on { K::On } else { K::Dim },
    );
    let playing = !source_nodes(&app.snap.graph, src).is_empty();
    if app.open_source == Some(i) {
        c.put(k.name - 1, y, "▾", K::Key);
    }
    c.put_fit(
        k.name,
        y,
        &src.name,
        k.name_w,
        if playing { K::Title } else { K::Dim },
    );
    if let Some(mx) = k.meter {
        let name = graph::source_meter_name(m, i);
        match meter_text(app, &name, 5) {
            Some(t) if playing => {
                c.put(mx, y, &t, K::Src((i % 4) as u8));
            }
            _ => {
                c.put(
                    mx,
                    y,
                    if playing {
                        "▁▁▁▁▁"
                    } else {
                        "·····"
                    },
                    K::Dim,
                );
            }
        }
    }
    if src.strip.mute {
        c.put(k.vol, y, "mute", K::Bad);
    } else {
        c.put(k.vol, y, &format!("{:>3}%", src.strip.volume), K::Plain);
    }
    c.put(k.arrow, y, "→", K::Dim);
    put_route(
        c,
        k.arrow + 2,
        y,
        &src.strip.route_text(),
        k.route_w,
        !src.strip.on,
    );
    if !playing && k.name_w > 20 {
        let t = if src.by == MatchBy::App {
            "not playing"
        } else {
            "not plugged in"
        };
        let len = src.name.chars().count() as i32;
        if len + 2 + t.chars().count() as i32 <= k.name_w {
            c.put(k.name + len + 2, y, t, K::Dim);
        }
    }
}

fn channels(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) {
    let bw = l.mx - l.cx - 1;
    let s = sel(app, Focus::Channels);
    let mut y = l.top;
    for p in 1..=m.pairs {
        if y + 2 > l.bottom {
            break;
        }
        let (a, b) = (p * 2 - 1, p * 2);
        c.put(
            l.cx,
            y,
            &format!("┌{}┐", "─".repeat(bw as usize - 2)),
            K::Dim,
        );
        c.put(l.cx + 1, y, "─ ", K::Dim);
        c.put(l.cx + 3, y, &a.to_string(), K::Ch(a));
        let n = a.to_string().len() as i32;
        c.put(l.cx + 3 + n, y, " ", K::Dim);
        c.put(l.cx + 4 + n, y, &b.to_string(), K::Ch(b));
        c.put(l.cx + 4 + n + b.to_string().len() as i32, y, " ", K::Dim);
        c.put(l.cx, y + 1, "│", K::Dim);
        c.put(l.cx + bw - 1, y + 1, "│", K::Dim);
        let count = pair_sources(m, p);
        let t = if l.wide {
            if count == 0 {
                "nothing yet".to_string()
            } else {
                plural(count, "source", "sources")
            }
        } else {
            format!("{count} in")
        };
        c.put_fit(
            l.cx + 2,
            y + 1,
            &t,
            bw - 3,
            if count == 0 { K::Dim } else { K::Plain },
        );
        c.put(
            l.cx,
            y + 2,
            &format!("└{}┘", "─".repeat(bw as usize - 2)),
            K::Dim,
        );
        if super::pair_unheard(m, p) {
            c.put_fit(l.cx + 1, y + 2, " not heard ", bw - 2, K::Bad);
        }
        if s == Some(p as usize - 1) {
            c.bg(l.cx + 1, y + 1, bw - 2, Bg::Sel);
        }
        y += 4;
    }
    if m.pairs < crate::setup::MAX_PAIRS && y <= l.bottom {
        if s == Some(m.pairs as usize) {
            c.bg(l.cx, y, bw, Bg::Sel);
        }
        let label = if l.wide { "+ add pair  " } else { "+ pair  " };
        let n = c.put(l.cx, y, label, K::Dim);
        c.put(l.cx + n, y, "c", K::Key);
    }
}

fn listen(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) {
    let s = sel(app, Focus::Listen);
    let mut y = l.top;
    let rows = app.listen_rows();
    let vx = l.mx + l.mw - 4;
    let g = &app.snap.graph;
    if m.listen.is_empty() {
        let t: &[&str] = if m.kind == MixKind::Mic {
            &["nothing, so you don't", "hear yourself"]
        } else {
            &["nothing, so you only", "hear it where apps play it"]
        };
        for (j, line) in t.iter().enumerate() {
            c.put_fit(l.mx + 2, y + j as i32, line, l.mw - 2, K::Dim);
        }
        y += 3;
    }
    for (ri, r) in rows.iter().enumerate() {
        if y > l.bottom {
            break;
        }
        let selected = s == Some(ri);
        if selected {
            c.bg(l.mx, y, l.mw + 1, Bg::Sel);
        }
        match *r {
            Row::Item(i) => {
                let o = &m.listen[i];
                let here = g.node_by_name(&o.output).is_some();
                c.put(
                    l.mx,
                    y,
                    if o.strip.on { "[on]" } else { "[off]" },
                    if o.strip.on { K::On } else { K::Dim },
                );
                if app.open_listen == Some(i) {
                    c.put(l.mx + 5, y, "▾", K::Key);
                }
                c.put_fit(
                    l.mx + 6,
                    y,
                    &o.name,
                    l.mw - 6,
                    if here { K::Title } else { K::Dim },
                );
                let off = !o.strip.on || !m.on;
                if off {
                    c.dim(l.mx, y, l.mw + 1);
                }
                y += 1;
                if app.open_listen != Some(i) {
                    let t = if here {
                        format!("hears {}", hears_text(o))
                    } else {
                        "not plugged in".into()
                    };
                    c.put_fit(l.mx + 6, y, &t, vx - l.mx - 7, K::Dim);
                    if o.strip.mute {
                        c.put(vx, y, "mute", K::Bad);
                    } else {
                        c.put(vx, y, &format!("{:>3}%", o.strip.volume), K::Plain);
                    }
                    if off {
                        c.dim(l.mx, y, l.mw + 1);
                    }
                    y += 2;
                }
            }
            Row::Side(i, right) => {
                let o = &m.listen[i];
                c.put(l.mx + 8, y, if right { "right" } else { "left" }, K::Plain);
                let side = if right { &o.strip.right } else { &o.strip.left };
                let t = if side.is_empty() {
                    "hears nothing".to_string()
                } else {
                    format!(
                        "hears {}",
                        side.iter()
                            .map(|c| c.to_string())
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                };
                c.put_fit(l.mx + 15, y, &t, l.mw - 15, K::Plain);
                y += 1;
                if right {
                    y += 1;
                }
            }
            Row::Level(i) => {
                let o = &m.listen[i];
                level_line(
                    c,
                    l.mx + 6,
                    y,
                    l.mw - 6,
                    o.strip.volume,
                    o.strip.mute,
                    o.strip.on,
                );
                y += 1;
            }
            Row::Balance(i) => {
                balance_line(c, l.mx + 6, y, l.mw - 6, m.listen[i].strip.balance);
                y += 1;
            }
            Row::Add => {
                let label = if l.wide {
                    "+ add an output  "
                } else {
                    "+ add output  "
                };
                let n = c.put(l.mx + 2, y, label, K::Dim);
                c.put(l.mx + 2 + n, y, "a", K::Key);
                y += 1;
            }
        }
    }
}

/// The line under an opened source or output: volume, mute and on or off,
/// each with its key.
fn level_line(c: &mut Canvas, x: i32, y: i32, maxw: i32, volume: u8, mute: bool, on: bool) {
    let bar_w = (maxw - 28).clamp(3, 10);
    let filled = ((volume.min(100) as i32 * bar_w + 50) / 100).min(bar_w);
    let mut bar = "█".repeat(filled as usize);
    bar += &"░".repeat((bar_w - filled) as usize);
    let s = |t: &str, k: K| (t.to_string(), k);
    let groups = [
        vec![
            s("- +", K::Key),
            (format!(" {bar}"), if mute { K::Dim } else { K::On }),
            (format!(" {volume:>3}%"), K::Plain),
        ],
        vec![
            s("  m", K::Key),
            if mute {
                s(" muted", K::Bad)
            } else {
                s(" not muted", K::Dim)
            },
        ],
        vec![
            s("  o", K::Key),
            if on {
                s(" on", K::On)
            } else {
                s(" off", K::Dim)
            },
        ],
    ];
    put_groups(c, x, y, maxw, &groups);
}

/// The balance line under an opened source or output.
fn balance_line(c: &mut Canvas, x: i32, y: i32, maxw: i32, balance: i8) {
    let w = if maxw >= 40 { 11 } else { 9 };
    let pos = ((balance as i32 + 100) * (w - 1) + 100) / 200;
    let track: String = (0..w).map(|i| if i == pos { '●' } else { '─' }).collect();
    let what = if balance == 0 {
        "middle".to_string()
    } else {
        super::balance_text(balance)
            .trim_start_matches("balance ")
            .to_string()
    };
    let s = |t: &str, k: K| (t.to_string(), k);
    let mut groups = vec![
        vec![
            s("←→", K::Key),
            s(" L ", K::Dim),
            (track, K::Plain),
            s(" R", K::Dim),
        ],
        vec![(format!("  {what}"), K::Plain)],
    ];
    if balance != 0 {
        groups.push(vec![s("  b", K::Key), s(" middle", K::Dim)]);
    }
    put_groups(c, x, y, maxw, &groups);
}

/// Writes groups of pieces one after another, and stops before a group
/// that doesn't fit, so a key is never shown without its word.
fn put_groups(c: &mut Canvas, x: i32, y: i32, maxw: i32, groups: &[Vec<(String, K)>]) {
    let mut cx = x;
    for g in groups {
        let n: i32 = g.iter().map(|(t, _)| t.chars().count() as i32).sum();
        if cx + n > x + maxw {
            break;
        }
        for (t, k) in g {
            cx += c.put(cx, y, t, *k);
        }
    }
}

fn mic_summary(c: &mut Canvas, app: &App, l: &Lay, m: &Mix, y: i32) {
    if y + 2 > l.bottom {
        return;
    }
    let x = l.sx + 1;
    let maxw = l.w - x - 2;
    let g = &app.snap.graph;
    let label = format!("{} HEARS", m.name.to_uppercase());
    let on: Vec<String> = m
        .sources
        .iter()
        .filter(|s| s.strip.on && !s.strip.mute)
        .map(|s| {
            if s.strip.volume == 100 {
                s.name.clone()
            } else {
                format!("{} at {}%", s.name, s.strip.volume)
            }
        })
        .collect();
    let what = if on.is_empty() {
        "nothing yet".to_string()
    } else {
        on.join(", ")
    };
    let n = c.put_fit(x, y, &label, 24, K::Head);
    c.put_fit(x + n + 2, y, &what, maxw - n - 2, K::Plain);
    c.put_fit(
        x,
        y + 1,
        "Apps can pick it as a mic. Anything in it goes to the call.",
        maxw,
        K::Dim,
    );
    // An app in a mic mix that is also recording: likely a call in a browser.
    let mut yy = y + 3;
    for s in m
        .sources
        .iter()
        .filter(|s| s.strip.on && s.by == MatchBy::App)
    {
        let recording = g.nodes.values().any(|n| {
            !n.ours
                && n.class == "Stream/Input/Audio"
                && (n.app == s.match_name || n.name == s.match_name)
        });
        if !recording || yy + 2 > l.bottom {
            continue;
        }
        let lines = [
            format!(
                "⚠ {} is also using a mic right now, maybe for a call.",
                s.match_name
            ),
            "  If the call plays there too, its sound goes into this mix, and the people on"
                .to_string(),
            "  the call hear themselves. Play the music from another app instead.".to_string(),
        ];
        for (j, t) in lines.iter().enumerate() {
            c.put_fit(x, yy + j as i32, t, maxw, K::Bad);
        }
        yy += 4;
    }
}

// ----- details: the wires --------------------------------------------------

struct PortRow {
    label: String,
    y: i32,
    /// Channels this port's sound goes to (sources) or comes from (outputs).
    chans: Vec<u8>,
    dim: bool,
}

fn src_ports(g: &Graph, s: &Source) -> Vec<(String, Side)> {
    let nodes = source_nodes(g, s);
    if let Some(n) = nodes.first() {
        let ports = g.sound_outputs(n);
        if !ports.is_empty() {
            return ports
                .iter()
                .map(|p| (channel_word(&p.channel), g.port_side(n, p)))
                .collect();
        }
    }
    vec![("left".into(), Side::Left), ("right".into(), Side::Right)]
}

fn out_ports(g: &Graph, o: &Listen) -> Vec<(String, Side)> {
    if let Some(n) = g.node_by_name(&o.output) {
        let ports = g.ports_of(n.id, Dir::In);
        if !ports.is_empty() {
            return ports
                .iter()
                .map(|p| {
                    let s = graph::side_of(&p.channel);
                    let s = if s == Side::Neither && ports.len() == 1 {
                        Side::Both
                    } else {
                        s
                    };
                    (channel_word(&p.channel), s)
                })
                .collect();
        }
    }
    vec![("left".into(), Side::Left), ("right".into(), Side::Right)]
}

fn chans_for(side: Side, left: &[u8], right: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = match side {
        Side::Left => left.to_vec(),
        Side::Right => right.to_vec(),
        Side::Both => left.iter().chain(right.iter()).copied().collect(),
        Side::Neither => vec![],
    };
    v.sort();
    v.dedup();
    v
}

fn details(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) {
    let g = &app.snap.graph;
    let chans = m.channels() as i32;
    // Columns: port dots, channel dots, output dots.
    let pdot = l.sx + l.sw - 12;
    let cin = l.cx;
    let cout = cin + 11;
    let odot = l.mx + 4;
    let ss = sel(app, Focus::Sources);
    let ls = sel(app, Focus::Listen);
    let srows = app.source_rows();
    let sel_src = ss.and_then(|r| srows.get(r)).and_then(|r| r.item());

    // Sources and their ports.
    let mut y = l.top;
    let mut ports: Vec<PortRow> = vec![];
    if m.kind == MixKind::Output {
        c.put(l.sx + 6, y, "Apps sent here", K::Dim);
        y += 1;
        for (label, side) in [("front left", Side::Left), ("front right", Side::Right)] {
            c.put(l.sx + 2, y, label, K::Dim);
            c.put(pdot, y, "●", K::Dim);
            ports.push(PortRow {
                label: label.into(),
                y,
                chans: chans_for(side, &[1], &[2]),
                dim: true,
            });
            y += 1;
        }
        y += 1;
    }
    for (i, s) in m.sources.iter().enumerate() {
        if y + 2 > l.bottom - 6 {
            break;
        }
        if sel_src == Some(i) {
            c.bg(l.sx, y, pdot - l.sx - 1, Bg::Sel);
        }
        let k = src_cols(l, m);
        c.put(
            l.sx,
            y,
            if s.strip.on { "[on]" } else { "[off]" },
            if s.strip.on { K::On } else { K::Dim },
        );
        c.put_fit(l.sx + 6, y, &s.name, 9, K::Title);
        if let Some(t) = meter_text(app, &graph::source_meter_name(m, i), 5) {
            c.put(l.sx + 16, y, &t, K::Src((i % 4) as u8));
        }
        c.put(
            l.sx + 22,
            y,
            &if s.strip.mute {
                "mute".to_string()
            } else {
                format!("{:>3}%", s.strip.volume)
            },
            K::Plain,
        );
        let _ = k;
        let off = !s.strip.on || !m.on;
        if off {
            c.dim(l.sx, y, pdot - l.sx);
        }
        y += 1;
        for (label, side) in src_ports(g, s) {
            c.put_fit(l.sx + 2, y, &label, 22, K::Plain);
            c.put(pdot, y, "●", K::Plain);
            ports.push(PortRow {
                label,
                y,
                chans: chans_for(side, &s.strip.left, &s.strip.right),
                dim: off,
            });
            y += 1;
        }
        y += 1;
    }

    // Channel dots, a pair per group.
    let mut chan_y = vec![0i32; chans as usize + 1];
    let mut cy = l.top + 1;
    for p in 1..=m.pairs {
        let (a, b) = (p * 2 - 1, p * 2);
        c.put(cin + 3, cy, &a.to_string(), K::Ch(a));
        c.put(
            cin + 4 + a.to_string().len() as i32,
            cy,
            &b.to_string(),
            K::Ch(b),
        );
        for (j, ch) in [a, b].into_iter().enumerate() {
            let yy = cy + 1 + j as i32;
            chan_y[ch as usize] = yy;
            c.put(cin, yy, "●", K::Ch(ch));
            c.put(
                cin + 2,
                yy,
                &format!("{ch} {}", if j == 0 { "left" } else { "right" }),
                K::Plain,
            );
            c.put(cout, yy, "●", K::Ch(ch));
        }
        cy += 5;
    }

    // Outputs and their ports.
    let mut oy = l.top;
    let mut outs: Vec<PortRow> = vec![];
    for (i, o) in m.listen.iter().enumerate() {
        if ls.is_some_and(|r| app.listen_rows().get(r).and_then(|r| r.item()) == Some(i)) {
            c.bg(l.mx + 5, oy, l.mw - 4, Bg::Sel);
        }
        c.put(
            l.mx + 5,
            oy,
            if o.strip.on { "[on]" } else { "[off]" },
            if o.strip.on { K::On } else { K::Dim },
        );
        c.put_fit(l.mx + 11, oy, &o.name, l.mw - 16, K::Title);
        c.put(
            l.mx + l.mw - 4,
            oy,
            &format!("{:>3}%", o.strip.volume),
            K::Plain,
        );
        let off = !o.strip.on || !m.on;
        if off {
            c.dim(l.mx + 5, oy, l.mw - 4);
        }
        oy += 1;
        for (label, side) in out_ports(g, o) {
            c.put(odot, oy, "●", K::Plain);
            c.put_fit(odot + 2, oy, &label, l.mw - 7, K::Plain);
            outs.push(PortRow {
                label,
                y: oy,
                chans: chans_for(side, &o.strip.left, &o.strip.right),
                dim: off,
            });
            oy += 1;
        }
        oy += 1;
    }

    // Wires: each channel gets its own lane, so wires of one colour run together.
    let lanes_in = (cin - pdot - 2).max(1);
    let step_in = (lanes_in / chans.max(1)).clamp(1, 2);
    for p in &ports {
        for ch in &p.chans {
            if (*ch as i32) > chans {
                continue;
            }
            let lane = pdot + 2 + (*ch as i32 - 1) * step_in;
            c.wire(
                pdot + 1,
                p.y,
                lane.min(cin - 2),
                cin - 1,
                chan_y[*ch as usize],
                K::Ch(*ch),
                p.dim,
            );
        }
    }
    let lanes_out = (odot - cout - 2).max(1);
    let step_out = (lanes_out / chans.max(1)).clamp(1, 2);
    for o in &outs {
        for ch in &o.chans {
            if (*ch as i32) > chans {
                continue;
            }
            let lane = cout + 2 + (*ch as i32 - 1) * step_out;
            c.wire(
                cout + 1,
                chan_y[*ch as usize],
                lane.min(odot - 2),
                odot - 1,
                o.y,
                K::Ch(*ch),
                o.dim,
            );
        }
    }
    let _ = (
        &outs.first().map(|o| &o.label),
        &ports.first().map(|p| &p.label),
    );

    // PipeWire names, for people who want to find things in other tools.
    let mut ty = y.max(cy).max(oy) + 1;
    if ty + 2 <= l.bottom {
        c.put(l.sx + 2, ty, "pipewire names", K::Head);
        ty += 1;
        let mut rows = vec![(m.name.clone(), m.node_name())];
        for s in &m.sources {
            rows.push((s.name.clone(), s.match_name.clone()));
        }
        for o in &m.listen {
            rows.push((o.name.clone(), o.output.clone()));
        }
        for (a, b) in rows {
            if ty > l.bottom {
                break;
            }
            c.put_fit(l.sx + 2, ty, &a, 16, K::Plain);
            c.put_fit(l.sx + 19, ty, &b, l.w - l.sx - 22, K::Dim);
            ty += 1;
        }
    }
}

// ----- footer and dialogs --------------------------------------------------

fn footer(c: &mut Canvas, app: &App, l: &Lay) {
    let y = l.h - 3;
    let main = if app.status.0.starts_with('⚠') {
        K::Bad
    } else {
        K::Plain
    };
    let n = c.put_fit(2, y, &app.status.0, l.w - 4, main);
    if !app.status.1.is_empty() {
        c.put_fit(2 + n + 3, y, &app.status.1, l.w - 7 - n, K::Dim);
    }
    if let Err(e) = &app.saved {
        c.put_fit(
            2,
            y,
            &format!("Couldn't save your setup: {e}"),
            l.w - 4,
            K::Bad,
        );
    }
    let mut keys = footer_keys(app, l.wide);
    // The last one or two (? and q) always stay; drop row keys from the
    // end until everything fits.
    let keep = if l.wide { 2 } else { 1 };
    let need = |(k, d): &(&str, &str)| (k.chars().count() + d.chars().count() + 4) as i32;
    while keys.len() > keep && 2 + keys.iter().map(need).sum::<i32>() > l.w - 2 {
        keys.remove(keys.len() - keep - 1);
    }
    let mut x = 2;
    for kd in &keys {
        if x + need(kd) > l.w - 2 {
            break;
        }
        let (k, d) = kd;
        x += c.put(x, l.h - 2, k, K::Key);
        x += c.put(x, l.h - 2, &format!(" {d}   "), K::Dim);
    }
}

/// The keys at the bottom: the ones that work on the row you're on, most
/// useful first. Narrow windows show fewer and shorter ones.
fn footer_keys(app: &App, wide: bool) -> Vec<(&'static str, &'static str)> {
    const CHANNEL: (&str, &str) = ("1-9", "channel (3 = pair 3 4)");
    let row = match app.focus {
        Focus::Sources => app.selected_source_row(),
        Focus::Listen => app.selected_listen_row(),
        _ => None,
    };
    let item = |add: &'static str| -> Vec<(&'static str, &'static str)> {
        match row {
            Some(Row::Item(_)) => vec![
                CHANNEL,
                ("⏎", "open"),
                ("- +", "volume"),
                ("m", "mute"),
                ("o", "on or off"),
                ("x", "remove"),
            ],
            Some(Row::Level(_)) => vec![
                ("- +", "volume"),
                ("shift - +", "by 1%"),
                ("m", "mute"),
                ("o", "on or off"),
                ("esc", "close"),
            ],
            Some(Row::Balance(_)) => vec![
                ("←→", "balance"),
                ("shift ←→", "by 1%"),
                ("b", "middle"),
                ("esc", "close"),
            ],
            Some(Row::Side(..)) => vec![
                ("1-9", "channel on or off for this side"),
                ("x", "clear this side"),
                ("esc", "close"),
            ],
            Some(Row::Add) | None => vec![("⏎", add), ("tab", "next column")],
        }
    };
    let mut v: Vec<(&'static str, &'static str)> = if app.details && wide {
        vec![
            ("↑↓", "move"),
            CHANNEL,
            ("⏎", "open"),
            ("a", "add"),
            ("t", "separate tracks"),
            ("i", "simple view"),
        ]
    } else {
        match app.focus {
            Focus::Mixes => {
                if app.row(Focus::Mixes) >= app.setup.mixes.len() {
                    vec![("⏎", "new mix"), ("tab", "next column")]
                } else {
                    vec![
                        ("↑↓", "pick a mix"),
                        ("tab", "next column"),
                        ("space", "mix on or off"),
                        ("n", "new mix"),
                        ("d", "delete"),
                        ("e", "rename"),
                    ]
                }
            }
            Focus::Channels => {
                let on_pair = app
                    .current()
                    .is_some_and(|m| app.row(Focus::Channels) < m.pairs as usize);
                if on_pair {
                    vec![
                        ("⏎", "what goes in and who hears it"),
                        ("c", "add pair"),
                        ("x", "remove last pair"),
                        ("- +", "mix volume"),
                    ]
                } else {
                    vec![("⏎", "add pair"), ("- +", "mix volume")]
                }
            }
            Focus::Sources => item("add source"),
            Focus::Listen => item("add output"),
        }
    };
    if wide {
        v.push(("?", "all keys"));
        v.push(("q", "close"));
    } else {
        // Short words so the important keys still fit.
        for k in v.iter_mut() {
            k.1 = match k.1 {
                "channel (3 = pair 3 4)" => "channel",
                "what goes in and who hears it" => "list",
                "channel on or off for this side" => "channel",
                "mix on or off" => "on/off",
                "on or off" => "on/off",
                "next column" => "next",
                d => d,
            };
        }
        v.push(("?", "keys"));
    }
    v
}

fn center(l: &Lay, w: i32, h: i32) -> (i32, i32) {
    let w = w.min(l.w - 2);
    let x = ((l.w - w) / 2).max(1);
    let y = ((l.h - h) / 2).max(1);
    (x, y)
}

fn buttons(c: &mut Canvas, x: i32, w: i32, y: i32, a: &str, b: &str, first: bool) {
    let a = format!("[ {a} ]");
    let b = format!("[ {b} ]");
    let total = (a.chars().count() + b.chars().count() + 5) as i32;
    let bx = x + (w - total) / 2;
    c.put(bx, y, &a, K::Title);
    let b_x = bx + a.chars().count() as i32 + 5;
    c.put(b_x, y, &b, K::Title);
    if first {
        c.bg(bx, y, a.chars().count() as i32, Bg::Sel);
    } else {
        c.bg(b_x, y, b.chars().count() as i32, Bg::Sel);
    }
}

fn text_box(
    c: &mut Canvas,
    l: &Lay,
    title: &str,
    w: i32,
    lines: &[(&str, K)],
    btn: Option<(&str, &str, bool)>,
) {
    let h = lines.len() as i32 + 4 + if btn.is_some() { 2 } else { 0 };
    let (x, y) = center(l, w, h);
    let w = w.min(l.w - 2);
    c.dialog(x, y, w, h, title);
    for (j, (t, k)) in lines.iter().enumerate() {
        c.put_fit(x + 3, y + 2 + j as i32, t, w - 5, *k);
    }
    if let Some((a, b, first)) = btn {
        buttons(c, x, w, y + h - 3, a, b, first);
    }
}

fn dialog(c: &mut Canvas, app: &App, l: &Lay, d: &Dialog) {
    let mix_name = app.current().map(|m| m.name.clone()).unwrap_or_default();
    match d {
        Dialog::Help => {
            let left = [
                ("↑↓ ←→", "move"),
                ("tab", "next column"),
                ("1-9", "channel: 3 is the pair 3 4"),
                ("⏎", "open a row, or list a pair"),
                ("x", "take it off"),
                ("a", "add a source or output"),
                ("c", "add a channel pair"),
                ("n", "new mix"),
                ("d", "delete a mix"),
                ("e", "rename a mix"),
                ("t", "separate tracks on or off"),
            ];
            let right = [
                ("- +", "volume"),
                ("shift - +", "volume by 1%"),
                ("m", "mute"),
                ("o", "on or off"),
                ("space", "mix on or off"),
                ("←→ b", "balance, on its row"),
                ("i", "details on or off"),
                ("?", "this list"),
                ("q", "close Tsunagi"),
                ("R", "reset everything"),
                ("", ""),
            ];
            let w = 76;
            // Two lines per key when there's room, one when there isn't.
            let gap = if l.h >= left.len() as i32 * 2 + 5 {
                2
            } else {
                1
            };
            let h = left.len() as i32 * gap + 4 - gap + 1;
            let (x, y) = center(l, w, h);
            let w = w.min(l.w - 2);
            c.dialog(x, y, w, h, "Keys");
            for (j, ((ka, da), (kb, db))) in left.iter().zip(right.iter()).enumerate() {
                let yy = y + 2 + j as i32 * gap;
                if yy >= y + h - 1 {
                    break;
                }
                c.put(x + 3, yy, ka, K::Key);
                c.put_fit(x + 13, yy, da, 28, K::Plain);
                if w > 50 {
                    c.put(x + 42, yy, kb, K::Key);
                    c.put_fit(x + 53, yy, db, w - 55, K::Plain);
                }
            }
        }
        Dialog::Close { yes } => {
            let n = app.setup.mixes.iter().filter(|m| m.on).count();
            let first = if n == 0 {
                "Nothing is live, so closing changes nothing.".to_string()
            } else {
                format!(
                    "Closing removes your {} and wires.",
                    plural(n, "live mix", "live mixes")
                )
            };
            let lines = [
                (first.as_str(), K::Plain),
                ("They'll be back next time you open this.", K::Plain),
                ("", K::Plain),
                (
                    "←→ picks a button, ⏎ presses it. y closes, esc stays.",
                    K::Dim,
                ),
            ];
            text_box(
                c,
                l,
                "Close Tsunagi?",
                60,
                &lines,
                Some(("Close", "Stay", *yes)),
            );
        }
        Dialog::Reset { yes } => {
            let n = app.setup.mixes.len();
            let mixes = if n == 1 {
                "  your mix and all its wires".to_string()
            } else {
                format!("  your {n} mixes and all their wires")
            };
            let lines = [
                ("This removes:", K::Plain),
                (mixes.as_str(), K::Plain),
                ("  your saved setup, so nothing comes back", K::Plain),
                ("  next time you open Tsunagi", K::Plain),
                ("", K::Plain),
                (
                    "Not touched: your speakers, mics and other devices,",
                    K::Dim,
                ),
                ("other apps' settings, and PipeWire's own config.", K::Dim),
                ("", K::Plain),
                (
                    "←→ picks a button, ⏎ presses it. y resets, esc cancels.",
                    K::Plain,
                ),
            ];
            text_box(
                c,
                l,
                "Reset everything?",
                62,
                &lines,
                Some(("Reset everything", "Cancel", *yes)),
            );
        }
        Dialog::DeleteMix { yes } => {
            let lines = [
                ("This removes the mix and its wires, and takes it", K::Plain),
                ("out of your saved setup.", K::Plain),
                ("", K::Plain),
                (
                    "←→ picks a button, ⏎ presses it. y deletes, esc keeps it.",
                    K::Plain,
                ),
            ];
            text_box(
                c,
                l,
                &format!("Delete {mix_name}?"),
                64,
                &lines,
                Some(("Delete", "Keep", *yes)),
            );
        }
        Dialog::Pair { pair, sel } => {
            let (a, b) = (pair * 2 - 1, pair * 2);
            let Some(m) = app.current() else { return };
            let tick = |inn: &[u8], right: &[u8]| {
                let l = inn.contains(&a);
                let r = right.contains(&b);
                let any = inn.iter().chain(right).any(|c| *c == a || *c == b);
                if l && r {
                    "[x]"
                } else if any {
                    "[-]"
                } else {
                    "[ ]"
                }
            };
            let mut lines: Vec<(String, String, K, bool)> = vec![];
            lines.push(("GOES INTO IT".into(), String::new(), K::Head, false));
            if m.sources.is_empty() {
                lines.push(("  no sources yet".into(), String::new(), K::Dim, false));
            }
            for (j, s) in m.sources.iter().enumerate() {
                lines.push((
                    format!("{} {}", tick(&s.strip.left, &s.strip.right), s.name),
                    if s.strip.on {
                        String::new()
                    } else {
                        "off".into()
                    },
                    K::Plain,
                    j == *sel,
                ));
            }
            lines.push((String::new(), String::new(), K::Plain, false));
            lines.push(("HEARD ON".into(), String::new(), K::Head, false));
            if m.listen.is_empty() {
                lines.push(("  no outputs yet".into(), String::new(), K::Dim, false));
            }
            for (j, o) in m.listen.iter().enumerate() {
                lines.push((
                    format!("{} {}", tick(&o.strip.left, &o.strip.right), o.name),
                    if o.strip.on {
                        String::new()
                    } else {
                        "off".into()
                    },
                    K::Plain,
                    m.sources.len() + j == *sel,
                ));
            }
            pick_box(
                c,
                l,
                &format!("Channels {a} {b}"),
                &lines,
                &[
                    "[-] means only one side uses it.",
                    "space ticks or unticks, esc closes.",
                ],
            );
        }
        Dialog::Rename { name } => {
            let field = format!(
                "Name   [ {name}▏{} ]",
                " ".repeat(30usize.saturating_sub(name.chars().count()))
            );
            let lines = [
                (field.as_str(), K::Plain),
                ("", K::Plain),
                ("⏎ saves, esc cancels.", K::Dim),
            ];
            text_box(c, l, &format!("Rename {mix_name}"), 52, &lines, None);
        }
        Dialog::NewMix { name, template } => {
            let w = 64;
            let h = 21;
            let (x, y) = center(l, w, h);
            let w = w.min(l.w - 2);
            c.dialog(x, y, w, h, "New mix");
            let field = format!(
                "[ {name}▏{} ]",
                " ".repeat(34usize.saturating_sub(name.chars().count()))
            );
            c.put(x + 3, y + 2, "Name", K::Plain);
            c.put_fit(x + 16, y + 2, &field, w - 18, K::Plain);
            c.put(x + 3, y + 4, "Start from", K::Plain);
            for (j, (t, d)) in TEMPLATES.iter().enumerate() {
                let yy = y + 5 + j as i32 * 3;
                let on = j == *template;
                c.put(
                    x + 3,
                    yy,
                    if on { "(•)" } else { "( )" },
                    if on { K::Key } else { K::Dim },
                );
                c.put(x + 7, yy, t, if on { K::Title } else { K::Plain });
                c.put_fit(x + 7, yy + 1, d, w - 9, K::Dim);
                if on {
                    c.bg(x + 2, yy, w - 4, Bg::Sel);
                }
            }
            c.put_fit(
                x + 3,
                y + 15,
                "You can change everything after. It goes away when",
                w - 5,
                K::Dim,
            );
            c.put_fit(
                x + 3,
                y + 16,
                "you close Tsunagi and comes back next time.",
                w - 5,
                K::Dim,
            );
            buttons(c, x, w, y + 18, "Create", "Cancel", true);
        }
        Dialog::AddSource { apps, devices, sel } => {
            let mut lines: Vec<(String, String, K, bool)> = vec![];
            lines.push(("APPS PLAYING NOW".into(), String::new(), K::Head, false));
            if apps.is_empty() {
                lines.push((
                    "  nothing is playing right now".into(),
                    String::new(),
                    K::Dim,
                    false,
                ));
            }
            for (j, a) in apps.iter().enumerate() {
                lines.push((a.label.clone(), a.what.clone(), K::Plain, j == *sel));
            }
            lines.push((String::new(), String::new(), K::Plain, false));
            lines.push(("DEVICES AND MIXES".into(), String::new(), K::Head, false));
            if devices.is_empty() {
                lines.push(("  none".into(), String::new(), K::Dim, false));
            }
            for (j, d) in devices.iter().enumerate() {
                lines.push((
                    d.label.clone(),
                    d.what.clone(),
                    K::Plain,
                    apps.len() + j == *sel,
                ));
            }
            pick_box(
                c,
                l,
                &format!("Add to {mix_name}"),
                &lines,
                &[
                    "It goes to 1 2. Press a number after to move it.",
                    "⏎ adds, esc cancels.",
                ],
            );
        }
        Dialog::AddOutput { outputs, sel } => {
            let mut lines: Vec<(String, String, K, bool)> =
                vec![("OUTPUTS".into(), String::new(), K::Head, false)];
            if outputs.is_empty() {
                lines.push(("  none to add".into(), String::new(), K::Dim, false));
            }
            for (j, o) in outputs.iter().enumerate() {
                lines.push((o.label.clone(), o.what.clone(), K::Plain, j == *sel));
            }
            pick_box(
                c,
                l,
                &format!("Hear {mix_name} on"),
                &lines,
                &[
                    "It hears 1 2. Press a number after to change it.",
                    "⏎ adds, esc cancels.",
                ],
            );
        }
    }
}

fn pick_box(
    c: &mut Canvas,
    l: &Lay,
    title: &str,
    lines: &[(String, String, K, bool)],
    foot: &[&str],
) {
    let w = 56;
    let room = (l.h - 8 - foot.len() as i32 - 2).max(4) as usize;
    // Keep the selected line in view when the list is long.
    let selpos = lines.iter().position(|x| x.3).unwrap_or(0);
    let start = if lines.len() > room {
        selpos.saturating_sub(room - 1).min(lines.len() - room)
    } else {
        0
    };
    let shown = &lines[start..lines.len().min(start + room)];
    let h = shown.len() as i32 + foot.len() as i32 + 5;
    let (x, y) = center(l, w, h);
    let w = w.min(l.w - 2);
    c.dialog(x, y, w, h, title);
    for (j, (a, b, k, on)) in shown.iter().enumerate() {
        let yy = y + 2 + j as i32;
        if *k == K::Plain && !a.is_empty() {
            c.put(x + 3, yy, if *on { "▸" } else { " " }, K::Key);
            c.put_fit(x + 5, yy, a, w - 22, if *on { K::Title } else { K::Plain });
            c.put_fit(x + w - 16, yy, b, 14, K::Dim);
            if *on {
                c.bg(x + 2, yy, w - 4, Bg::Sel);
            }
        } else {
            c.put_fit(x + 3, yy, a, w - 5, *k);
        }
    }
    for (j, f) in foot.iter().enumerate() {
        c.put_fit(
            x + 3,
            y + h - 1 - foot.len() as i32 + j as i32 - 1,
            f,
            w - 5,
            K::Dim,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Graph, Port};
    use crate::setup::{Setup, Source};
    use std::path::PathBuf;

    fn node(id: u32, name: &str, class: &str, desc: &str) -> Node {
        Node {
            id,
            name: name.into(),
            class: class.into(),
            description: desc.into(),
            ..Default::default()
        }
    }

    pub fn sample_for_look() -> App {
        sample()
    }

    fn sample() -> App {
        let mut setup = Setup::default();
        let mut m = Mix::new("Stream Mix", "stream_mix", MixKind::Output);
        m.on = true;
        m.pairs = 2;
        m.sources
            .push(Source::new("Firefox", "Firefox", MatchBy::App));
        let mut mic = Source::new("USB Mic", "alsa_input.usb", MatchBy::Device);
        mic.strip.left = vec![3];
        mic.strip.right = vec![4];
        mic.strip.volume = 85;
        m.sources.push(mic);
        let mut hp = Listen::new("Headphones", "hp");
        hp.strip.left = vec![1, 3];
        hp.strip.right = vec![2, 4];
        hp.strip.volume = 70;
        m.listen.push(hp);
        setup.mixes.push(m);
        let mut app = App::new(setup, PathBuf::from("/nonexistent/setup.toml"));
        let mut g = Graph::default();
        g.nodes.insert(1, node(1, "hp", "Audio/Sink", "Headphones"));
        let mut ff = node(2, "ff", "Stream/Output/Audio", "");
        ff.app = "Firefox".into();
        g.nodes.insert(2, ff);
        for (id, n, ch, dir) in [
            (10, 1, "FL", Dir::In),
            (11, 1, "FR", Dir::In),
            (12, 2, "FL", Dir::Out),
            (13, 2, "FR", Dir::Out),
        ] {
            g.ports.insert(
                id,
                Port {
                    id,
                    node: n,
                    dir,
                    channel: ch.into(),
                    name: ch.into(),
                    index: id - 10,
                    monitor: false,
                },
            );
        }
        app.snap.graph = g;
        app
    }

    #[test]
    fn wide_screen_draws_all_columns() {
        let app = sample();
        let t = draw(&app, 116, 29).text();
        let title = format!("Tsunagi patchbay (v{})", env!("CARGO_PKG_VERSION"));
        assert!(t.contains(&title), "{t}");
        assert!(t.contains("Stream Mix"));
        assert!(t.contains("Firefox"));
        assert!(t.contains("USB Mic"));
        assert!(t.contains("┌─ 1 2"));
        assert!(t.contains("┌─ 3 4"));
        assert!(t.contains("hears 1 2 and 3 4"), "{t}");
        assert!(t.contains("Your mixes are back: 1 on"));
        for line in t.lines() {
            assert!(line.chars().count() <= 116);
        }
    }

    #[test]
    fn narrow_and_tiny_screens() {
        let app = sample();
        let t = draw(&app, 80, 24).text();
        assert!(t.contains("SOURCES"), "{t}");
        assert!(t.contains("1 in"), "{t}");
        let t = draw(&app, 50, 10).text();
        assert!(t.contains("bigger"), "{t}");
    }

    #[test]
    fn details_draw_wires() {
        let mut app = sample();
        app.details = true;
        let t = draw(&app, 116, 29).text();
        assert!(t.contains("pipewire names"), "{t}");
        assert!(t.contains("tsunagi.stream_mix"), "{t}");
        assert!(t.contains("● 1 left"), "{t}");
        assert!(t.contains('┐') || t.contains('┘'), "{t}");
    }

    #[test]
    fn dialogs_fit() {
        let mut app = sample();
        for d in [
            Dialog::Help,
            Dialog::Close { yes: true },
            Dialog::Reset { yes: false },
            Dialog::DeleteMix { yes: false },
            Dialog::Pair { pair: 1, sel: 0 },
            Dialog::NewMix {
                name: "Podcast".into(),
                template: 1,
            },
        ] {
            app.dialog = Some(d);
            for (w, h) in [(116, 29), (80, 24), (70, 20)] {
                let t = draw(&app, w, h).text();
                assert_eq!(t.lines().count(), h as usize);
            }
        }
    }

    #[test]
    fn hears_reads_like_words() {
        let mut l = Listen::new("x", "y");
        assert_eq!(hears_text(&l), "1 2");
        l.strip.left = vec![1, 3];
        l.strip.right = vec![2, 4];
        assert_eq!(hears_text(&l), "1 2 and 3 4");
        l.strip.right = vec![2];
        assert_eq!(hears_text(&l), "1 2 and 3");
        l.strip.left.clear();
        l.strip.right.clear();
        assert_eq!(hears_text(&l), "nothing");
    }

    fn press(app: &mut App, code: crossterm::event::KeyCode) {
        press_mod(app, code, crossterm::event::KeyModifiers::NONE);
    }

    fn press_mod(
        app: &mut App,
        code: crossterm::event::KeyCode,
        m: crossterm::event::KeyModifiers,
    ) {
        app.key(crossterm::event::KeyEvent::new(code, m));
    }

    use crossterm::event::KeyCode as Kc;

    #[test]
    fn dialog_buttons_move_and_pick() {
        let mut app = sample();
        // Delete starts on Keep: ⏎ keeps the mix.
        app.dialog = Some(Dialog::DeleteMix { yes: false });
        press(&mut app, Kc::Enter);
        assert_eq!(app.setup.mixes.len(), 1);
        assert!(app.dialog.is_none());
        // → moves to Delete, ⏎ deletes.
        app.dialog = Some(Dialog::DeleteMix { yes: false });
        press(&mut app, Kc::Right);
        assert_eq!(app.dialog, Some(Dialog::DeleteMix { yes: true }));
        let t = draw(&app, 116, 29).text();
        assert!(t.contains("[ Delete ]"), "{t}");
        press(&mut app, Kc::Tab);
        assert_eq!(app.dialog, Some(Dialog::DeleteMix { yes: false }));
        press(&mut app, Kc::Left);
        press(&mut app, Kc::Enter);
        assert!(app.setup.mixes.is_empty());
        // Close starts on Close; ← then ⏎ stays.
        let mut app = sample();
        app.dialog = Some(Dialog::Close { yes: true });
        press(&mut app, Kc::Left);
        press(&mut app, Kc::Enter);
        assert!(!app.quit && app.dialog.is_none());
        app.dialog = Some(Dialog::Close { yes: true });
        press(&mut app, Kc::Char('y'));
        assert!(app.quit);
        // Reset: esc cancels even with Reset picked.
        let mut app = sample();
        app.dialog = Some(Dialog::Reset { yes: false });
        press(&mut app, Kc::Right);
        press(&mut app, Kc::Esc);
        assert_eq!(app.setup.mixes.len(), 1);
    }

    #[test]
    fn shift_steps_volume_by_one() {
        let mut app = sample();
        app.focus = Focus::Sources;
        app.cur[Focus::Sources.index()] = 0; // Firefox at 100
        press(&mut app, Kc::Char('-'));
        assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 95);
        press(&mut app, Kc::Char('_'));
        assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 94);
        press(&mut app, Kc::Char('+'));
        assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 95);
        press(&mut app, Kc::Char('='));
        assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 100);
        // Terminals that report shift with the plain key.
        press_mod(
            &mut app,
            Kc::Char('-'),
            crossterm::event::KeyModifiers::SHIFT,
        );
        assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 99);
    }

    #[test]
    fn opened_row_shows_volume_and_balance() {
        let mut app = sample();
        app.focus = Focus::Sources;
        app.cur[Focus::Sources.index()] = 1; // USB Mic
        press(&mut app, Kc::Enter);
        let rows = app.source_rows();
        assert_eq!(
            &rows[1..7],
            &[
                Row::Item(1),
                Row::Level(1),
                Row::Balance(1),
                Row::Side(1, false),
                Row::Side(1, true),
                Row::Add
            ]
        );
        let t = draw(&app, 116, 29).text();
        assert!(t.contains("85%  m not muted  o on"), "{t}");
        assert!(t.contains("L ────●──── R  middle"), "{t}");
        // Balance row: → moves right, shift → by 1, b back to the middle.
        app.cur[Focus::Sources.index()] = 3;
        press(&mut app, Kc::Right);
        assert_eq!(app.setup.mixes[0].sources[1].strip.balance, 5);
        press_mod(&mut app, Kc::Right, crossterm::event::KeyModifiers::SHIFT);
        assert_eq!(app.setup.mixes[0].sources[1].strip.balance, 6);
        assert_eq!(app.focus, Focus::Sources, "arrows don't leave the row");
        let t = draw(&app, 116, 29).text();
        assert!(t.contains("6% right"), "{t}");
        press(&mut app, Kc::Char('b'));
        assert_eq!(app.setup.mixes[0].sources[1].strip.balance, 0);
        for _ in 0..30 {
            press(&mut app, Kc::Left);
        }
        assert_eq!(app.setup.mixes[0].sources[1].strip.balance, -100);
        assert!(draw(&app, 80, 24).text().contains("USB Mic"));
        // m and o work on the volume row.
        app.cur[Focus::Sources.index()] = 2;
        press(&mut app, Kc::Char('m'));
        assert!(app.setup.mixes[0].sources[1].strip.mute);
        let t = draw(&app, 116, 29).text();
        assert!(t.contains("m muted"), "{t}");
    }

    #[test]
    fn pair_list_ticks_sources_and_outputs() {
        let mut app = sample();
        app.focus = Focus::Channels;
        app.cur[Focus::Channels.index()] = 1; // pair 3 4
        press(&mut app, Kc::Enter);
        assert_eq!(app.dialog, Some(Dialog::Pair { pair: 2, sel: 0 }));
        let t = draw(&app, 116, 29).text();
        assert!(t.contains("Channels 3 4"), "{t}");
        assert!(t.contains("[ ] Firefox"), "{t}");
        assert!(t.contains("[x] USB Mic"), "{t}");
        assert!(t.contains("[x] Headphones"), "{t}");
        press(&mut app, Kc::Char(' '));
        assert_eq!(app.setup.mixes[0].sources[0].strip.left, vec![1, 3]);
        assert_eq!(app.setup.mixes[0].sources[0].strip.right, vec![2, 4]);
        press(&mut app, Kc::Down);
        press(&mut app, Kc::Down);
        press(&mut app, Kc::Char(' ')); // Headphones stop hearing 3 4
        assert_eq!(app.setup.mixes[0].listen[0].strip.left, vec![1]);
        // Now nothing hears 3 4.
        press(&mut app, Kc::Esc);
        let t = draw(&app, 116, 29).text();
        assert!(t.contains("not heard"), "{t}");
        assert!(super::super::pair_unheard(&app.setup.mixes[0], 2));
        app.setup.mixes[0].separate_tracks = true;
        assert!(!super::super::pair_unheard(&app.setup.mixes[0], 2));
    }

    #[test]
    fn sending_to_an_unheard_pair_says_so() {
        let mut app = sample();
        app.setup.mixes[0].listen[0].strip.left = vec![1];
        app.setup.mixes[0].listen[0].strip.right = vec![2];
        app.focus = Focus::Sources;
        app.cur[Focus::Sources.index()] = 0;
        press(&mut app, Kc::Char('3'));
        assert!(
            app.status.0.contains("Firefox now goes to 1 2 · 3 4"),
            "{:?}",
            app.status
        );
        assert!(
            app.status.1.starts_with("Nothing hears 3 4 yet"),
            "{:?}",
            app.status
        );
    }

    #[test]
    fn mic_on_speakers_warns() {
        let mut app = sample();
        let mut mic = node(3, "alsa_input.usb", "Audio/Source", "USB Mic");
        mic.class = "Audio/Source".into();
        app.snap.graph.nodes.insert(3, mic);
        // "Headphones" in the name: no warning.
        assert_eq!(app.feedback_warning(), None);
        // A name that doesn't say: may feed back.
        app.snap.graph.nodes.get_mut(&1).unwrap().description = "Built-in Audio".into();
        app.snap.graph.nodes.get_mut(&1).unwrap().name = "alsa_output.pci".into();
        app.setup.mixes[0].listen[0].output = "alsa_output.pci".into();
        let w = app.feedback_warning().unwrap();
        assert!(w.0.contains("may feed back"), "{w:?}");
        // Speakers: will feed back.
        app.snap.graph.nodes.get_mut(&1).unwrap().description = "Desk Speakers".into();
        let w = app.feedback_warning().unwrap();
        assert!(w.0.contains("will feed back"), "{w:?}");
        // The mic on a pair the output doesn't hear: fine.
        app.setup.mixes[0].listen[0].strip.left = vec![1];
        app.setup.mixes[0].listen[0].strip.right = vec![2];
        assert_eq!(app.feedback_warning(), None);
        // Apps aren't mics.
        app.setup.mixes[0].listen[0].strip.left = vec![1, 3];
        app.setup.mixes[0].sources[1].strip.mute = true;
        assert_eq!(app.feedback_warning(), None);
    }

    #[test]
    fn footer_follows_the_row() {
        let mut app = sample();
        app.focus = Focus::Sources;
        app.cur[Focus::Sources.index()] = 0;
        let t = draw(&app, 130, 29).text();
        assert!(t.contains("1-9 channel (3 = pair 3 4)"), "{t}");
        assert!(t.contains("x remove"), "{t}");
        assert!(t.contains("m mute"), "{t}");
        app.focus = Focus::Listen;
        app.cur[Focus::Listen.index()] = 0;
        let t = draw(&app, 130, 29).text();
        assert!(t.contains("x remove"), "{t}");
        let t = draw(&app, 80, 24).text();
        assert!(t.contains("? keys"), "{t}");
        app.focus = Focus::Channels;
        let t = draw(&app, 116, 29).text();
        assert!(t.contains("⏎ what goes in and who hears it"), "{t}");
    }

    #[test]
    fn adding_a_pair_names_its_key() {
        let mut app = sample();
        press(&mut app, Kc::Char('c'));
        assert_eq!(app.status.0, "Added channels 5 6 to Stream Mix");
        assert!(app.status.1.starts_with("press 5 "), "{:?}", app.status);
    }

    #[test]
    fn long_names_get_the_room() {
        let mut app = sample();
        app.setup.mixes[0].sources[1].name = "Built-in Audio Analog Stereo".into();
        app.setup.mixes[0].listen[0].name = "Built-in Audio Analog Stereo".into();
        let t = draw(&app, 140, 29).text();
        assert_eq!(t.matches("Built-in Audio Analog Stereo").count(), 2, "{t}");
    }

    #[test]
    fn details_say_separate_tracks() {
        let mut app = sample();
        app.details = true;
        assert!(draw(&app, 116, 29).text().contains("Separate tracks: off"));
        app.setup.mixes[0].separate_tracks = true;
        assert!(draw(&app, 116, 29).text().contains("Separate tracks: on"));
    }

    #[test]
    fn bars_follow_db() {
        assert_eq!(bar(0.0), '▁');
        assert_eq!(bar(1.0), '█');
        assert_eq!(bar(0.001), '▁');
    }
}

#[cfg(test)]
mod look {
    //! `cargo test --lib look -- --nocapture --ignored` prints the screens.
    use super::*;

    #[test]
    #[ignore]
    fn print_screens() {
        let mut app = super::tests::sample_for_look();
        for (w, h, details) in [(116, 29, false), (116, 29, true), (80, 24, false)] {
            app.details = details;
            println!("{}", draw(&app, w, h).text());
        }
        // An opened source and an opened output.
        app.focus = Focus::Sources;
        app.open_source = Some(1);
        app.open_listen = Some(0);
        app.cur[Focus::Sources.index()] = 3;
        for (w, h) in [(116, 29), (80, 24)] {
            println!("{}", draw(&app, w, h).text());
        }
        app.open_source = None;
        app.open_listen = None;
        app.focus = Focus::Channels;
        app.dialog = Some(Dialog::Pair { pair: 2, sel: 1 });
        println!("{}", draw(&app, 116, 29).text());
        app.dialog = None;
        app.details = false;
        for d in [
            Dialog::Help,
            Dialog::Close { yes: true },
            Dialog::Reset { yes: false },
            Dialog::NewMix {
                name: "Podcast".into(),
                template: 1,
            },
        ] {
            app.dialog = Some(d);
            println!("{}", draw(&app, 116, 29).text());
        }
    }
}
