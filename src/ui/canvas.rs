//! A character grid we paint the screen on, then copy into ratatui's buffer.
//!
//! Wires are drawn the way the mockup did it: every wire is its own "net",
//! each cell remembers which directions each net leaves it in, and at the
//! end every cell picks the box-drawing character that joins them. Where two
//! nets only cross (one straight down, one straight across), the vertical
//! one wins, so crossings don't look like joints.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

/// What a piece of text is, which picks its colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum K {
    #[default]
    Plain,
    /// Bold, for names.
    Title,
    /// Grey column headings.
    Head,
    /// Grey hints and frames.
    Dim,
    /// Yellow keys.
    Key,
    /// Green: on, saved.
    On,
    /// Red: problems.
    Bad,
    /// Channel n's colour (1-based).
    Ch(u8),
    /// A source's colour for its meter.
    Src(u8),
    /// Where wires of different colours join.
    Joint,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bg {
    /// The selected row in the focused column.
    Sel,
    /// The selected row elsewhere.
    Cur,
    /// Inside a dialog.
    Dlg,
}

const CH: [Color; 10] = [
    Color::Rgb(0xff, 0xd3, 0x5c),
    Color::Rgb(0x7a, 0xb8, 0xff),
    Color::Rgb(0xc9, 0xa0, 0xff),
    Color::Rgb(0xff, 0x8a, 0x8a),
    Color::Rgb(0x8f, 0xe0, 0xa0),
    Color::Rgb(0xff, 0x9f, 0x43),
    Color::Rgb(0x39, 0xd0, 0xc0),
    Color::Rgb(0xe8, 0x6b, 0xd6),
    Color::Rgb(0xf0, 0xe6, 0x8c),
    Color::Rgb(0x8f, 0xa8, 0xc8),
];

const SRC: [Color; 6] = [
    Color::Rgb(0xff, 0x9f, 0x43),
    Color::Rgb(0x39, 0xd0, 0xc0),
    Color::Rgb(0xe8, 0x6b, 0xd6),
    Color::Rgb(0x8f, 0xa8, 0xc8),
    Color::Rgb(0xff, 0xd3, 0x5c),
    Color::Rgb(0x7a, 0xb8, 0xff),
];

pub fn style(k: K, bg: Option<Bg>, dim: bool) -> Style {
    let mut s = match k {
        K::Plain => Style::default(),
        K::Title => Style::default().add_modifier(Modifier::BOLD),
        K::Head => Style::default()
            .fg(Color::Rgb(0x9a, 0xa3, 0xad))
            .add_modifier(Modifier::BOLD),
        K::Dim => Style::default().fg(Color::Rgb(0x6f, 0x78, 0x85)),
        K::Key => Style::default().fg(Color::Rgb(0xff, 0xd3, 0x5c)),
        K::On => Style::default().fg(Color::Rgb(0x8f, 0xe0, 0xa0)),
        K::Bad => Style::default().fg(Color::Rgb(0xff, 0x8a, 0x8a)),
        K::Ch(n) => Style::default().fg(CH[(n.max(1) as usize - 1) % CH.len()]),
        K::Src(n) => Style::default().fg(SRC[n as usize % SRC.len()]),
        K::Joint => Style::default().fg(Color::Rgb(0xb8, 0xc0, 0xca)),
    };
    if dim {
        s = s.add_modifier(Modifier::DIM);
    }
    match bg {
        Some(Bg::Sel) => s.bg(Color::Rgb(0x2b, 0x37, 0x47)),
        Some(Bg::Cur) => s.bg(Color::Rgb(0x1d, 0x24, 0x2e)),
        Some(Bg::Dlg) => s.bg(Color::Rgb(0x1a, 0x20, 0x29)),
        None => s,
    }
}

#[derive(Clone, Copy)]
struct Cell {
    c: char,
    k: K,
    bg: Option<Bg>,
    dim: bool,
}

const U: u8 = 1;
const R: u8 = 2;
const D: u8 = 4;
const L: u8 = 8;

#[derive(Clone, Copy)]
struct Edge {
    net: u32,
    bits: u8,
    k: K,
    dim: bool,
}

pub struct Canvas {
    pub w: u16,
    pub h: u16,
    cells: Vec<Cell>,
    edges: Vec<Vec<Edge>>,
    next_net: u32,
    /// Where the cursor is: the cells with the selected highlight, as
    /// (x, y, w, h), or a box (a channel pair) as (x0, y0, x1, y1).
    spot: Option<Spot>,
}

/// What the cursor is on, for the yellow highlight.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    /// Text on rows `y..y+h`, columns `x..x+w`.
    Rows { x: i32, y: i32, w: i32, h: i32 },
    /// A box whose own lines turn yellow.
    Box { x0: i32, y0: i32, x1: i32, y1: i32 },
}

/// How a cell's line joins its neighbours: up 1, right 2, down 4, left 8.
fn bits(ch: char) -> u8 {
    match ch {
        '│' => 0b0101,
        '─' => 0b1010,
        '┌' => 0b0110,
        '┐' => 0b1100,
        '└' => 0b0011,
        '┘' => 0b1001,
        '├' => 0b0111,
        '┤' => 0b1101,
        '┬' => 0b1110,
        '┴' => 0b1011,
        '┼' => 0b1111,
        _ => 0,
    }
}

fn glyph(b: u8) -> char {
    match b {
        0b0101 | 0b0001 | 0b0100 => '│',
        0b1010 | 0b0010 | 0b1000 => '─',
        0b0110 => '┌',
        0b1100 => '┐',
        0b0011 => '└',
        0b1001 => '┘',
        0b0111 => '├',
        0b1101 => '┤',
        0b1110 => '┬',
        0b1011 => '┴',
        0b1111 => '┼',
        _ => ' ',
    }
}

impl Canvas {
    pub fn new(w: u16, h: u16) -> Canvas {
        let n = w as usize * h as usize;
        Canvas {
            w,
            h,
            cells: vec![
                Cell {
                    c: ' ',
                    k: K::Plain,
                    bg: None,
                    dim: false
                };
                n
            ],
            edges: vec![vec![]; n],
            next_net: 0,
            spot: None,
        }
    }

    /// The selected highlight on one line, and remember it as where the
    /// cursor is. A line right under the last one, as wide, makes it taller.
    pub fn sel(&mut self, x: i32, y: i32, w: i32) {
        self.bg(x, y, w, Bg::Sel);
        self.spot = match self.spot {
            Some(Spot::Rows {
                x: sx,
                y: sy,
                w: sw,
                h,
            }) if sx == x && sw == w && sy + h == y => Some(Spot::Rows {
                x,
                y: sy,
                w,
                h: h + 1,
            }),
            _ => Some(Spot::Rows { x, y, w, h: 1 }),
        };
    }

    /// Say exactly where the cursor is (when it isn't one highlighted line).
    pub fn set_spot(&mut self, spot: Spot) {
        self.spot = Some(spot);
    }

    pub fn spot(&self) -> Option<Spot> {
        self.spot
    }

    pub fn ch(&self, x: i32, y: i32) -> char {
        self.idx(x, y).map(|j| self.cells[j].c).unwrap_or(' ')
    }

    /// A cell that a highlight may draw on: empty, or one of the grey lines
    /// of the frame or a dialog (never text and never a coloured wire).
    fn free(&self, x: i32, y: i32) -> bool {
        match self.idx(x, y) {
            None => false,
            Some(j) => {
                let c = self.cells[j];
                c.c == ' ' || (bits(c.c) != 0 && c.k == K::Dim)
            }
        }
    }

    /// Adds line directions to a cell, in yellow.
    fn join(&mut self, x: i32, y: i32, b: u8) {
        if let Some(j) = self.idx(x, y) {
            let g = glyph(bits(self.cells[j].c) | b);
            self.cells[j].c = g;
            self.cells[j].k = K::Key;
            self.cells[j].dim = false;
        }
    }

    /// A yellow line round x0..=x1, y0..=y1, joined to the lines already
    /// there. Draws nothing and returns false when a cell on the way holds
    /// text or a wire.
    pub fn ring(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
        let edge = (x0..=x1)
            .flat_map(|x| [(x, y0), (x, y1)])
            .chain((y0 + 1..y1).flat_map(|y| [(x0, y), (x1, y)]));
        if edge.clone().any(|(x, y)| !self.free(x, y)) {
            return false;
        }
        for x in x0 + 1..x1 {
            self.join(x, y0, 0b1010);
            self.join(x, y1, 0b1010);
        }
        for y in y0 + 1..y1 {
            self.join(x0, y, 0b0101);
            self.join(x1, y, 0b0101);
        }
        self.join(x0, y0, 0b0110);
        self.join(x1, y0, 0b1100);
        self.join(x0, y1, 0b0011);
        self.join(x1, y1, 0b1001);
        true
    }

    /// Yellow marks at both ends of a line: ▐ and ▌ in an empty cell, the
    /// line itself turned thick and yellow where a frame line is.
    pub fn marks(&mut self, x0: i32, x1: i32, y: i32) {
        for (x, half) in [(x0, '▐'), (x1, '▌')] {
            if !self.free(x, y) {
                continue;
            }
            let Some(j) = self.idx(x, y) else { continue };
            let c = &mut self.cells[j];
            c.c = match c.c {
                ' ' => half,
                '│' | '├' | '┤' | '┼' => '┃',
                '─' | '┬' | '┴' => '━',
                other => other,
            };
            c.k = K::Key;
            c.dim = false;
        }
    }

    /// Turns a box's own lines yellow.
    pub fn tint_box(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                if (y == y0 || y == y1 || x == x0 || x == x1)
                    && let Some(j) = self.idx(x, y)
                    && bits(self.cells[j].c) != 0
                {
                    self.cells[j].k = K::Key;
                    self.cells[j].dim = false;
                }
            }
        }
    }

    /// The yellow highlight round where the cursor is, the way the setting
    /// says. Call it last, after the wires are resolved.
    pub fn highlight(&mut self, how: crate::setup::Highlight) {
        use crate::setup::Highlight as H;
        let Some(spot) = self.spot else { return };
        if how == H::None {
            return;
        }
        match spot {
            Spot::Box { x0, y0, x1, y1 } => self.tint_box(x0, y0, x1, y1),
            Spot::Rows { x, y, w, h } => {
                // The right edge goes just past the highlight, or on its
                // last cell when something (a wire) sits right after it.
                let x0 = x - 1;
                let clear = |c: &Canvas, x1: i32| (y..y + h).all(|yy| c.free(x1, yy));
                let x1 = if clear(self, x + w) || !clear(self, x + w - 1) {
                    x + w
                } else {
                    x + w - 1
                };
                let ringed = how != H::Marks && self.ring(x0, y - 1, x1, y + h);
                if !ringed && how != H::Outline {
                    for yy in y..y + h {
                        self.marks(x0, x1, yy);
                    }
                }
            }
        }
    }

    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32)
            .then(|| y as usize * self.w as usize + x as usize)
    }

    /// Writes text; returns how many cells it took.
    pub fn put(&mut self, x: i32, y: i32, s: &str, k: K) -> i32 {
        let mut n = 0;
        for (i, ch) in s.chars().enumerate() {
            if let Some(j) = self.idx(x + i as i32, y) {
                self.cells[j].c = ch;
                self.cells[j].k = k;
                self.cells[j].dim = false;
            }
            n += 1;
        }
        n
    }

    /// Writes text cut to `max` cells, with … when it doesn't fit.
    pub fn put_fit(&mut self, x: i32, y: i32, s: &str, max: i32, k: K) -> i32 {
        if max <= 0 {
            return 0;
        }
        let len = s.chars().count() as i32;
        if len <= max {
            return self.put(x, y, s, k);
        }
        let cut: String = s.chars().take((max - 1) as usize).collect();
        self.put(x, y, &(cut + "…"), k)
    }

    pub fn dim(&mut self, x: i32, y: i32, w: i32) {
        for i in 0..w {
            if let Some(j) = self.idx(x + i, y) {
                self.cells[j].dim = true;
            }
        }
    }

    pub fn bg(&mut self, x: i32, y: i32, w: i32, bg: Bg) {
        for i in 0..w {
            if let Some(j) = self.idx(x + i, y) {
                self.cells[j].bg = Some(bg);
            }
        }
    }

    pub fn clear(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for yy in y..y + h {
            for xx in x..x + w {
                if let Some(j) = self.idx(xx, yy) {
                    self.cells[j] = Cell {
                        c: ' ',
                        k: K::Plain,
                        bg: None,
                        dim: false,
                    };
                    self.edges[j].clear();
                }
            }
        }
    }

    /// A box with a title in its top line.
    pub fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, title: &str, k: K) {
        self.put(
            x,
            y,
            &format!("┌{}┐", "─".repeat((w - 2).max(0) as usize)),
            k,
        );
        for j in 1..h - 1 {
            self.put(x, y + j, "│", k);
            self.put(x + w - 1, y + j, "│", k);
        }
        self.put(
            x,
            y + h - 1,
            &format!("└{}┘", "─".repeat((w - 2).max(0) as usize)),
            k,
        );
        if !title.is_empty() {
            self.put(x + 2, y, &format!(" {title} "), K::Title);
        }
    }

    /// A dialog: a cleared, shaded box. What's highlighted in it is where
    /// the cursor is from now on.
    pub fn dialog(&mut self, x: i32, y: i32, w: i32, h: i32, title: &str) {
        self.spot = None;
        self.clear(x, y, w, h);
        for j in 0..h {
            self.bg(x, y + j, w, Bg::Dlg);
        }
        self.frame(x, y, w, h, title, K::Dim);
    }

    fn add(&mut self, x: i32, y: i32, bits: u8, net: u32, k: K, dim: bool) {
        if let Some(j) = self.idx(x, y) {
            self.edges[j].push(Edge { net, bits, k, dim });
        }
    }

    fn step(&mut self, a: (i32, i32), b: (i32, i32), net: u32, k: K, dim: bool) {
        if b.0 > a.0 {
            self.add(a.0, a.1, R, net, k, dim);
            self.add(b.0, b.1, L, net, k, dim);
        } else if b.0 < a.0 {
            self.add(a.0, a.1, L, net, k, dim);
            self.add(b.0, b.1, R, net, k, dim);
        } else if b.1 > a.1 {
            self.add(a.0, a.1, D, net, k, dim);
            self.add(b.0, b.1, U, net, k, dim);
        } else if b.1 < a.1 {
            self.add(a.0, a.1, U, net, k, dim);
            self.add(b.0, b.1, D, net, k, dim);
        }
    }

    /// A wire from (x1,y1) right to `lane`, along the lane to y2, then right
    /// to (x2,y2). Wires that share a start and colour merge into one net,
    /// so a port going to two channels splits with ├ instead of crossing.
    #[allow(clippy::too_many_arguments)]
    pub fn wire(&mut self, x1: i32, y1: i32, lane: i32, x2: i32, y2: i32, k: K, dim: bool) {
        let net = self.next_net;
        self.next_net += 1;
        self.add(x1, y1, L, net, k, dim);
        self.add(x2, y2, R, net, k, dim);
        let mut pts = vec![];
        for x in x1..=lane {
            pts.push((x, y1));
        }
        if y1 != y2 {
            let dy = if y2 > y1 { 1 } else { -1 };
            let mut y = y1 + dy;
            while y != y2 + dy {
                pts.push((lane, y));
                y += dy;
            }
        }
        for x in lane + 1..=x2 {
            pts.push((x, y2));
        }
        for i in 1..pts.len() {
            self.step(pts[i - 1], pts[i], net, k, dim);
        }
    }

    /// Picks the box-drawing character for every cell that wires pass.
    pub fn resolve(&mut self) {
        for j in 0..self.cells.len() {
            let e = &self.edges[j];
            if e.is_empty() {
                continue;
            }
            // Merge each net's directions in this cell.
            let mut nets: Vec<(u32, u8, K, bool)> = vec![];
            for q in e {
                if let Some(n) = nets.iter_mut().find(|n| n.0 == q.net) {
                    n.1 |= q.bits;
                } else {
                    nets.push((q.net, q.bits, q.k, q.dim));
                }
            }
            let v = nets.iter().find(|n| n.1 == U | D);
            let h = nets.iter().find(|n| n.1 == L | R);
            let all_straight = nets.iter().all(|n| n.1 == U | D || n.1 == L | R);
            let (bits, k, dim) = if let (true, Some(v), Some(_)) = (all_straight, v, h) {
                (U | D, v.2, v.3)
            } else {
                let bits = nets.iter().fold(0, |a, n| a | n.1);
                let mut ks: Vec<K> = nets.iter().map(|n| n.2).collect();
                ks.dedup();
                let k = if ks.len() > 1 { K::Joint } else { ks[0] };
                (bits, k, nets.iter().all(|n| n.3))
            };
            let c = match bits {
                5 | 1 | 4 => '│',
                10 | 2 | 8 => '─',
                6 => '┌',
                12 => '┐',
                3 => '└',
                9 => '┘',
                7 => '├',
                13 => '┤',
                14 => '┬',
                11 => '┴',
                15 => '┼',
                _ => '─',
            };
            self.cells[j].c = c;
            self.cells[j].k = k;
            self.cells[j].dim = dim;
        }
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        for y in 0..self.h.min(area.height) {
            for x in 0..self.w.min(area.width) {
                let c = self.cells[y as usize * self.w as usize + x as usize];
                if let Some(cell) = buf.cell_mut((area.x + x, area.y + y)) {
                    let mut s = [0u8; 4];
                    cell.set_symbol(c.c.encode_utf8(&mut s));
                    cell.set_style(style(c.k, c.bg, c.dim));
                }
            }
        }
    }

    /// The screen as plain text (for tests and screenshots).
    pub fn text(&self) -> String {
        let mut out = String::new();
        for y in 0..self.h {
            let line: String = (0..self.w)
                .map(|x| self.cells[y as usize * self.w as usize + x as usize].c)
                .collect();
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_split_wire_joins() {
        let mut c = Canvas::new(12, 4);
        c.wire(0, 0, 4, 10, 0, K::Ch(1), false);
        c.wire(0, 0, 4, 10, 2, K::Ch(1), false);
        c.resolve();
        let t = c.text();
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines[0], "────┬──────");
        assert_eq!(lines[1], "    │");
        assert_eq!(lines[2], "    └──────");
    }

    #[test]
    fn ring_joins_lines_and_skips_text() {
        let mut c = Canvas::new(10, 5);
        c.put(0, 0, "──────────", K::Dim);
        c.sel(3, 2, 3);
        c.highlight(crate::setup::Highlight::Both);
        let t = c.text();
        let l: Vec<&str> = t.lines().collect();
        assert_eq!(l[0], "──────────");
        assert_eq!(l[1], "  ┌───┐");
        assert_eq!(l[2], "  │   │");
        assert_eq!(l[3], "  └───┘");
        // Text right above: no room, so marks instead.
        let mut c = Canvas::new(10, 3);
        c.put(0, 0, "text text", K::Plain);
        c.sel(3, 1, 3);
        c.highlight(crate::setup::Highlight::Both);
        assert_eq!(c.text().lines().nth(1).unwrap(), "  ▐   ▌");
        let mut c = Canvas::new(10, 3);
        c.put(0, 0, "text text", K::Plain);
        c.sel(3, 1, 3);
        c.highlight(crate::setup::Highlight::Outline);
        assert_eq!(c.text().lines().nth(1).unwrap(), "");
    }

    #[test]
    fn crossings_stay_straight() {
        let mut c = Canvas::new(10, 5);
        c.wire(0, 2, 8, 9, 2, K::Ch(1), false);
        c.wire(0, 0, 4, 9, 4, K::Ch(2), false);
        c.resolve();
        let t = c.text();
        assert_eq!(t.lines().nth(2).unwrap().chars().nth(4), Some('│'));
    }
}
