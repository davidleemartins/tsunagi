//! The main screen's columns: mixes, sources, channels and where you hear
//! the mix, plus the volume and balance lines of an opened row.

use super::*;

pub(super) fn mixes_panel(c: &mut Canvas, app: &App, l: &Lay) {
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
            c.sel(1, y, 21);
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
        c.sel(1, y, 21);
    }
    c.put(2, y, "+ new mix  ", K::Dim);
    c.put(13, y, "n", K::Key);
    if app.details
        && let Some(m) = app.current()
    {
        mix_details(c, app, m, y + 2, l.bottom);
    }
}

pub(super) fn mix_details(c: &mut Canvas, app: &App, m: &Mix, mut y: i32, bottom: i32) {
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
        c.put(2, y, "s", K::Key);
        c.put(5, y, "output or mic", K::Dim);
    }
    y += 1;
    if y <= bottom {
        c.put(2, y, "i", K::Key);
        c.put(5, y, "hide details", K::Dim);
    }
}

pub(super) fn mix_tabs(c: &mut Canvas, app: &App, l: &Lay) {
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
            c.sel(start, 1, x - start);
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
        c.sel(start, 1, x - start);
    }
}

pub(super) fn headings(c: &mut Canvas, app: &App, l: &Lay) {
    let k = |f: Focus| if app.focus == f { K::Title } else { K::Head };
    let x0 = l.sx + 1;
    c.put(x0, l.hy, "GOES INTO IT", k(Focus::Sources));
    if !(app.details && l.wide) {
        c.put(l.cx, l.hy, "CHANNELS", k(Focus::Channels));
        c.put(l.mx + 1, l.hy, "LISTEN ON", k(Focus::Listen));
    } else {
        c.put(l.cx + 2, l.hy, "CHANNELS", k(Focus::Channels));
        c.put(l.mx + 5, l.hy, "LISTEN ON", k(Focus::Listen));
    }
}

/// Columns inside a source row.
pub(super) struct SrcCols {
    name: i32,
    name_w: i32,
    meter: Option<i32>,
    vol: i32,
    arrow: i32,
    route_w: i32,
}

/// Source columns. The route column is only as wide as the longest route,
/// so names get the rest.
pub(super) fn src_cols(l: &Lay, m: &Mix) -> SrcCols {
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
pub(super) fn sources(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) -> i32 {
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
                if selected && !app.on_chan() {
                    c.sel(l.sx, y, l.sw + 1);
                }
                source_line(c, app, l, &k, m, i, src, y);
                if dim_all || !src.strip.on {
                    c.dim(l.sx, y, l.sw + 1);
                }
                if selected && app.on_chan() {
                    // The cursor is on "→ 3 4": only the channels light up.
                    let n = (src.strip.route_text().chars().count() as i32).min(k.route_w);
                    let w = (n + 4).min(l.sx + l.sw + 1 - (k.arrow - 1));
                    c.sel(k.arrow - 1, y, w);
                }
                y += 1;
                if app.open_source != Some(i) {
                    y += 1;
                }
            }
            Row::Side(i, right) => {
                let src = &m.sources[i];
                if selected {
                    c.sel(l.sx, y, l.sw + 1);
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
                    c.sel(l.sx, y, l.sw + 1);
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
                    c.sel(l.sx, y, l.sw + 1);
                }
                let w = l.sx + l.sw - k.name;
                balance_line(c, k.name, y, w, m.sources[i].strip.balance);
                y += 1;
            }
            Row::Add => {
                if selected {
                    c.sel(l.sx, y, l.sw + 1);
                }
                let n = c.put(l.sx + 2, y, "+ add source  ", K::Dim);
                c.put(l.sx + 2 + n, y, "a", K::Key);
                y += 1;
            }
            Row::Record => {}
        }
    }
    y
}

#[allow(clippy::too_many_arguments)]
pub(super) fn source_line(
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
        let name = graph::source_meter_name(m, src.id);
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

pub(super) fn channels(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) {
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
        if app
            .rec
            .as_ref()
            .is_some_and(|r| r.mix_id == m.id && r.loud(p))
        {
            c.put_fit(l.cx + 1, y + 2, " too loud ", bw - 2, K::Bad);
        } else if crate::ui::pair_unheard(m, p) {
            c.put_fit(l.cx + 1, y + 2, " not heard ", bw - 2, K::Bad);
        }
        if s == Some(p as usize - 1) {
            c.sel(l.cx + 1, y + 1, bw - 2);
            c.set_spot(Spot::Box {
                x0: l.cx,
                y0: y,
                x1: l.cx + bw - 1,
                y1: y + 2,
            });
        }
        y += 4;
    }
    if m.pairs < crate::setup::MAX_PAIRS && y <= l.bottom {
        if s == Some(m.pairs as usize) {
            c.sel(l.cx, y, bw);
        }
        let label = if l.wide { "+ add pair  " } else { "+ pair  " };
        let n = c.put(l.cx, y, label, K::Dim);
        c.put(l.cx + n, y, "c", K::Key);
    }
}

pub(super) fn listen(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) {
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
        if selected && !(app.on_chan() && matches!(r, Row::Item(_))) {
            c.sel(l.mx, y, l.mw + 1);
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
                    let all = m.pairs > 1
                        && (1..=m.pairs).all(|p| {
                            o.strip.left.contains(&(p * 2 - 1)) && o.strip.right.contains(&(p * 2))
                        });
                    let t = if here && all {
                        "hears all".to_string()
                    } else if here {
                        format!("hears {}", hears_text(o))
                    } else {
                        "not plugged in".into()
                    };
                    let n = c.put_fit(l.mx + 6, y, &t, vx - l.mx - 7, K::Dim);
                    if selected && app.on_chan() {
                        // Only the channels light up.
                        c.sel(l.mx + 5, y, n + 2);
                    } else if selected {
                        // The outline goes round both lines of the output.
                        c.set_spot(Spot::Rows {
                            x: l.mx,
                            y: y - 1,
                            w: l.mw + 1,
                            h: 2,
                        });
                    }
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
            Row::Record => {
                let rec = app.rec.as_ref().filter(|r| r.mix_id == m.id);
                if let Some(r) = rec {
                    c.put(l.mx + 1, y, "● REC", K::Bad);
                    c.put(l.mx + 7, y, "Record", K::Title);
                    let t = crate::record::clock(r.secs);
                    let n = t.chars().count() as i32;
                    c.put(l.mx + l.mw - n, y, &t, K::Bad);
                    let t = format!("{}, r stops", plural_files(r.files()));
                    c.put_fit(l.mx + 7, y + 1, &t, l.mw - 7, K::Dim);
                } else {
                    c.put(l.mx + 1, y, "○", K::Dim);
                    c.put(l.mx + 7, y, "Record", K::Title);
                    c.put(l.mx + l.mw - 1, y, "r", K::Key);
                    c.put_fit(l.mx + 7, y + 1, "one file per pair", l.mw - 7, K::Dim);
                    if !m.on {
                        c.dim(l.mx, y, l.mw + 1);
                    }
                }
                if selected {
                    c.sel(l.mx, y + 1, l.mw + 1);
                    c.set_spot(Spot::Rows {
                        x: l.mx,
                        y,
                        w: l.mw + 1,
                        h: 2,
                    });
                }
                y += 3;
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
pub(super) fn level_line(
    c: &mut Canvas,
    x: i32,
    y: i32,
    maxw: i32,
    volume: u8,
    mute: bool,
    on: bool,
) {
    // A slider like the balance line under it: the filled part is the
    // volume, the dot is where it is. Past 100% the dot stays at the end.
    // Same start and width as the balance track, so the two line up.
    let w = if maxw >= 40 { 11 } else { 9 };
    let pos = (volume.min(100) as i32 * (w - 1) + 50) / 100;
    let filled: String = (0..pos).map(|_| '━').collect();
    let rest: String = (pos + 1..w).map(|_| '─').collect();
    let s = |t: &str, k: K| (t.to_string(), k);
    let groups = [
        vec![
            s("←→", K::Key),
            s("   ", K::Plain),
            (filled, if mute { K::Dim } else { K::On }),
            s("●", K::Plain),
            (rest, K::Dim),
            (format!(" {volume:>3}%"), K::Plain),
        ],
        vec![
            s("  m", K::Key),
            if mute {
                s(" muted", K::Bad)
            } else {
                s(" mute", K::Dim)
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
pub(super) fn balance_line(c: &mut Canvas, x: i32, y: i32, maxw: i32, balance: i8) {
    let w = if maxw >= 40 { 11 } else { 9 };
    let pos = ((balance as i32 + 100) * (w - 1) + 100) / 200;
    let track: String = (0..w).map(|i| if i == pos { '●' } else { '─' }).collect();
    let what = if balance == 0 {
        "middle".to_string()
    } else {
        crate::ui::balance_text(balance)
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
pub(super) fn put_groups(c: &mut Canvas, x: i32, y: i32, maxw: i32, groups: &[Vec<(String, K)>]) {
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

pub(super) fn mic_summary(c: &mut Canvas, app: &App, l: &Lay, m: &Mix, y: i32) {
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
        let mics: Vec<&crate::graph::Node> = g
            .nodes
            .values()
            .filter(|n| {
                !n.ours
                    && n.class == "Stream/Input/Audio"
                    && (n.app == s.match_name || n.name == s.match_name)
            })
            .collect();
        if mics.is_empty() || yy + 2 > l.bottom {
            continue;
        }
        // Recording from this very mix: its own sound goes back into the call.
        let mix_node = g.node_by_name(&m.node_name()).map(|n| n.id);
        let echo = mix_node.is_some_and(|id| {
            g.links
                .values()
                .any(|lk| lk.out_node == id && mics.iter().any(|n| n.id == lk.in_node))
        });
        let lines = if echo {
            [
                format!(
                    "⚠ {} uses {} as its mic, and {} is also in {}.",
                    s.name, m.name, s.name, m.name
                ),
                "  The caller's voice goes back into the call, so they hear themselves."
                    .to_string(),
                format!(
                    "  Take {} out of {}. To record the caller, use an output mix.",
                    s.name, m.name
                ),
            ]
        } else {
            [
                format!(
                    "⚠ {} is also using a mic right now, maybe for a call.",
                    s.match_name
                ),
                "  If the call plays there too, its sound goes into this mix, and the people on"
                    .to_string(),
                "  the call hear themselves. Play the music from another app instead.".to_string(),
            ]
        };
        for (j, t) in lines.iter().enumerate() {
            c.put_fit(x, yy + j as i32, t, maxw, K::Bad);
        }
        yy += 4;
    }
}

// ----- details: the wires --------------------------------------------------
