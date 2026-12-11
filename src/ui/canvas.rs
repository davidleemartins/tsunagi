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

    /// A dialog: a cleared, shaded box.
    pub fn dialog(&mut self, x: i32, y: i32, w: i32, h: i32, title: &str) {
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
    fn crossings_stay_straight() {
        let mut c = Canvas::new(10, 5);
        c.wire(0, 2, 8, 9, 2, K::Ch(1), false);
        c.wire(0, 0, 4, 9, 4, K::Ch(2), false);
        c.resolve();
        let t = c.text();
        assert_eq!(t.lines().nth(2).unwrap().chars().nth(4), Some('│'));
    }
}
