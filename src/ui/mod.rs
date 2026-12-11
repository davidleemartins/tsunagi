//! The screen: what's selected, what each key does, and the main loop.

pub mod canvas;
pub mod draw;

use crate::engine::{Cmd, Engine, Event, Options, Snapshot};
use crate::graph::Node;
use crate::setup::{
    self, Listen, MAX_PAIRS, MAX_VOLUME, MatchBy, Mix, MixKind, Setup, Sides, Source,
};
use crossterm::event::{self, Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Apps added to a mic mix start this quiet, so music sits under your voice.
pub const MIC_MIX_APP_VOLUME: u8 = 30;
/// How many level readings each meter keeps for its little graph.
const METER_HISTORY: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    Mixes,
    Sources,
    Channels,
    Listen,
}

impl Focus {
    fn next(self) -> Focus {
        match self {
            Focus::Mixes => Focus::Sources,
            Focus::Sources => Focus::Channels,
            Focus::Channels => Focus::Listen,
            Focus::Listen => Focus::Mixes,
        }
    }
    fn prev(self) -> Focus {
        match self {
            Focus::Mixes => Focus::Listen,
            Focus::Sources => Focus::Mixes,
            Focus::Channels => Focus::Sources,
            Focus::Listen => Focus::Channels,
        }
    }
    fn index(self) -> usize {
        self as usize
    }
}

/// A row in the Sources or Listen on column.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    /// A whole source or output.
    Item(usize),
    /// One side of an opened item: false = left, true = right.
    Side(usize, bool),
    /// The "+ add" row.
    Add,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub label: String,
    pub what: String,
    pub match_name: String,
    pub by: MatchBy,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Help,
    AddSource {
        apps: Vec<Pick>,
        devices: Vec<Pick>,
        sel: usize,
    },
    AddOutput {
        outputs: Vec<Pick>,
        sel: usize,
    },
    NewMix {
        name: String,
        template: usize,
    },
    Rename {
        name: String,
    },
    DeleteMix,
    Close,
    Reset,
}

pub const TEMPLATES: [(&str, &str); 3] = [
    (
        "Apps for a stream",
        "apps you pick on 1 2, heard in your headphones",
    ),
    (
        "Mic plus music for calls",
        "your mic with music under it; calls hear a mic",
    ),
    ("Empty", "nothing added yet"),
];

pub struct App {
    pub setup: Setup,
    pub path: PathBuf,
    pub snap: Snapshot,
    /// Recent levels per meter name, newest last.
    pub levels: HashMap<String, VecDeque<f32>>,
    pending: HashMap<String, f32>,
    last_push: Instant,
    pub mix: usize,
    pub focus: Focus,
    pub cur: [usize; 4],
    pub open_source: Option<usize>,
    pub open_listen: Option<usize>,
    pub details: bool,
    pub dialog: Option<Dialog>,
    pub status: (String, String),
    pub saved: Result<(), String>,
    pub quit: bool,
    /// The setup changed and the engine should hear about it.
    pub apply: bool,
    /// Reset asked to move defaults off our mixes.
    pub fix_defaults: bool,
}

impl App {
    pub fn new(setup: Setup, path: PathBuf) -> App {
        let status = if setup.mixes.is_empty() {
            (
                "No mixes yet.".to_string(),
                "Press n to make one.".to_string(),
            )
        } else {
            let on: Vec<&Mix> = setup.mixes.iter().filter(|m| m.on).collect();
            let off: Vec<&str> = setup
                .mixes
                .iter()
                .filter(|m| !m.on)
                .map(|m| m.name.as_str())
                .collect();
            let mut s = format!("Your mixes are back: {} on", on.len());
            if !off.is_empty() {
                s += &format!(", {} off", off.join(", "));
            }
            (s, "closing removes them again".to_string())
        };
        App {
            setup,
            path,
            snap: Snapshot::default(),
            levels: HashMap::new(),
            pending: HashMap::new(),
            last_push: Instant::now(),
            mix: 0,
            focus: Focus::Mixes,
            cur: [0; 4],
            open_source: None,
            open_listen: None,
            details: false,
            dialog: None,
            status,
            saved: Ok(()),
            quit: false,
            apply: true,
            fix_defaults: false,
        }
    }

    pub fn current(&self) -> Option<&Mix> {
        self.setup.mixes.get(self.mix)
    }

    fn current_mut(&mut self) -> Option<&mut Mix> {
        self.setup.mixes.get_mut(self.mix)
    }

    // ----- rows -----------------------------------------------------------

    pub fn source_rows(&self) -> Vec<Row> {
        let mut v = vec![];
        if let Some(m) = self.current() {
            for i in 0..m.sources.len() {
                v.push(Row::Item(i));
                if self.open_source == Some(i) {
                    v.push(Row::Side(i, false));
                    v.push(Row::Side(i, true));
                }
            }
            v.push(Row::Add);
        }
        v
    }

    pub fn listen_rows(&self) -> Vec<Row> {
        let mut v = vec![];
        if let Some(m) = self.current() {
            for i in 0..m.listen.len() {
                v.push(Row::Item(i));
                if self.open_listen == Some(i) {
                    v.push(Row::Side(i, false));
                    v.push(Row::Side(i, true));
                }
            }
            v.push(Row::Add);
        }
        v
    }

    /// Pair rows (0-based pair index), and the "+ add pair" row when allowed.
    pub fn channel_rows(&self) -> usize {
        match self.current() {
            Some(m) => m.pairs as usize + usize::from(m.pairs < MAX_PAIRS),
            None => 0,
        }
    }

    fn rows_in(&self, f: Focus) -> usize {
        match f {
            Focus::Mixes => self.setup.mixes.len() + 1,
            Focus::Sources => self.source_rows().len(),
            Focus::Channels => self.channel_rows(),
            Focus::Listen => self.listen_rows().len(),
        }
    }

    pub fn row(&self, f: Focus) -> usize {
        self.cur[f.index()].min(self.rows_in(f).saturating_sub(1))
    }

    pub fn selected_source_row(&self) -> Option<Row> {
        self.source_rows().get(self.row(Focus::Sources)).copied()
    }

    pub fn selected_listen_row(&self) -> Option<Row> {
        self.listen_rows().get(self.row(Focus::Listen)).copied()
    }

    // ----- engine news ----------------------------------------------------

    pub fn on_levels(&mut self, l: HashMap<String, f32>) {
        for (k, v) in l {
            let e = self.pending.entry(k).or_insert(0.0);
            *e = e.max(v);
        }
        if self.last_push.elapsed() >= Duration::from_millis(120) {
            self.last_push = Instant::now();
            for (k, v) in self.pending.drain() {
                let h = self.levels.entry(k).or_default();
                h.push_back(v);
                while h.len() > METER_HISTORY {
                    h.pop_front();
                }
            }
        }
    }

    // ----- changes --------------------------------------------------------

    /// Saves the setup and tells the engine. Called after every change.
    fn changed(&mut self) {
        self.saved = setup::save(&self.path, &self.setup);
        self.apply = true;
    }

    fn say(&mut self, main: impl Into<String>, rest: impl Into<String>) {
        self.status = (main.into(), rest.into());
    }

    fn select_mix(&mut self, i: usize) {
        self.mix = i;
        self.open_source = None;
        self.open_listen = None;
        self.cur[Focus::Sources.index()] = 0;
        self.cur[Focus::Channels.index()] = 0;
        self.cur[Focus::Listen.index()] = 0;
    }

    pub fn key(&mut self, k: KeyEvent) {
        if k.kind == KeyEventKind::Release {
            return;
        }
        if k.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(k.code, KeyCode::Char('c') | KeyCode::Char('q'))
        {
            self.dialog = Some(Dialog::Close);
            return;
        }
        if self.dialog.is_some() {
            self.dialog_key(k);
            return;
        }
        let n = self.rows_in(self.focus);
        let f = self.focus.index();
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.cur[f] = self.row(self.focus).saturating_sub(1);
                if self.focus == Focus::Mixes && self.cur[f] < self.setup.mixes.len() {
                    self.select_mix(self.cur[f]);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.cur[f] = (self.row(self.focus) + 1).min(n.saturating_sub(1));
                if self.focus == Focus::Mixes && self.cur[f] < self.setup.mixes.len() {
                    self.select_mix(self.cur[f]);
                }
            }
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => self.move_focus(true),
            KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => self.move_focus(false),
            KeyCode::Enter => self.enter(),
            KeyCode::Esc => {
                if let Some(i) = self.open_source.take() {
                    self.cur[Focus::Sources.index()] = self
                        .source_rows()
                        .iter()
                        .position(|r| *r == Row::Item(i))
                        .unwrap_or(0);
                }
                if let Some(i) = self.open_listen.take() {
                    self.cur[Focus::Listen.index()] = self
                        .listen_rows()
                        .iter()
                        .position(|r| *r == Row::Item(i))
                        .unwrap_or(0);
                }
            }
            KeyCode::Char('?') => self.dialog = Some(Dialog::Help),
            KeyCode::Char('q') => self.dialog = Some(Dialog::Close),
            KeyCode::Char('R') => self.dialog = Some(Dialog::Reset),
            KeyCode::Char('i') => self.details = !self.details,
            KeyCode::Char('n') => {
                self.dialog = Some(Dialog::NewMix {
                    name: self.next_mix_name(),
                    template: 0,
                })
            }
            KeyCode::Char('a') => {
                if self.focus == Focus::Listen {
                    self.open_add_output();
                } else {
                    self.open_add_source();
                }
            }
            KeyCode::Char('c') => self.add_pair(),
            KeyCode::Char('d') => {
                if self.current().is_some() {
                    self.dialog = Some(Dialog::DeleteMix);
                }
            }
            KeyCode::Char('e') | KeyCode::F(2) => {
                if let Some(m) = self.current() {
                    self.dialog = Some(Dialog::Rename {
                        name: m.name.clone(),
                    });
                }
            }
            KeyCode::Char(' ') => self.toggle_mix(),
            KeyCode::Char('o') => self.toggle_on(),
            KeyCode::Char('t') => self.toggle_tracks(),
            KeyCode::Char('m') => self.toggle_mute(),
            KeyCode::Char('-') | KeyCode::Char('_') => self.volume(-5),
            KeyCode::Char('+') | KeyCode::Char('=') => self.volume(5),
            KeyCode::Char('x') | KeyCode::Delete | KeyCode::Backspace => self.take_off(),
            KeyCode::Char(c @ '0'..='9') => {
                let ch = if c == '0' { 10 } else { c as u8 - b'0' };
                self.number(ch);
            }
            _ => {}
        }
    }

    fn move_focus(&mut self, forward: bool) {
        if self.current().is_none() {
            self.focus = Focus::Mixes;
            return;
        }
        self.focus = if forward {
            self.focus.next()
        } else {
            self.focus.prev()
        };
    }

    fn next_mix_name(&self) -> String {
        let n = self.setup.mixes.len() + 1;
        if n == 1 {
            "My Mix".into()
        } else {
            format!("Mix {n}")
        }
    }

    fn enter(&mut self) {
        match self.focus {
            Focus::Mixes => {
                if self.row(Focus::Mixes) >= self.setup.mixes.len() {
                    self.dialog = Some(Dialog::NewMix {
                        name: self.next_mix_name(),
                        template: 0,
                    });
                } else {
                    self.focus = Focus::Sources;
                }
            }
            Focus::Sources => match self.selected_source_row() {
                Some(Row::Item(i)) | Some(Row::Side(i, _)) => {
                    self.open_source = if self.open_source == Some(i) {
                        None
                    } else {
                        Some(i)
                    };
                    self.cur[Focus::Sources.index()] = self
                        .source_rows()
                        .iter()
                        .position(|r| *r == Row::Item(i))
                        .unwrap_or(0);
                }
                Some(Row::Add) => self.open_add_source(),
                None => {}
            },
            Focus::Channels => {
                if let Some(m) = self.current()
                    && self.row(Focus::Channels) >= m.pairs as usize
                {
                    self.add_pair();
                }
            }
            Focus::Listen => match self.selected_listen_row() {
                Some(Row::Item(i)) | Some(Row::Side(i, _)) => {
                    self.open_listen = if self.open_listen == Some(i) {
                        None
                    } else {
                        Some(i)
                    };
                    self.cur[Focus::Listen.index()] = self
                        .listen_rows()
                        .iter()
                        .position(|r| *r == Row::Item(i))
                        .unwrap_or(0);
                }
                Some(Row::Add) => self.open_add_output(),
                None => {}
            },
        }
    }

    /// A number key: on a whole source or output it turns a pair on or off
    /// (3 means the pair 3 4); on an opened side it turns one channel on or off.
    fn number(&mut self, ch: u8) {
        let Some(m) = self.current() else { return };
        let chans = m.channels();
        let pairs = m.pairs;
        let name = m.name.clone();
        if ch > chans {
            let more = if pairs < MAX_PAIRS {
                "  press c to add a pair"
            } else {
                ""
            };
            self.say(format!("{name} has {chans} channels"), more);
            return;
        }
        let pair = ch.div_ceil(2);
        let row = match self.focus {
            Focus::Sources => self.selected_source_row().map(|r| (true, r)),
            Focus::Listen => self.selected_listen_row().map(|r| (false, r)),
            _ => None,
        };
        let Some((is_src, row)) = row else {
            self.say(
                "Pick a source or an output first",
                "then press a channel number",
            );
            return;
        };
        let mix = self.mix;
        let m = &mut self.setup.mixes[mix];
        let (item, name): (&mut dyn Sides, String) = match (is_src, row) {
            (true, Row::Item(i)) | (true, Row::Side(i, _)) => {
                let n = m.sources[i].name.clone();
                (&mut m.sources[i], format!("{n} now goes to"))
            }
            (false, Row::Item(i)) | (false, Row::Side(i, _)) => {
                let n = m.listen[i].name.clone();
                (&mut m.listen[i], format!("{n} now hears"))
            }
            (_, Row::Add) => return,
        };
        match row {
            Row::Item(_) => item.toggle_pair(pair),
            Row::Side(_, right) => item.toggle_side(right, ch),
            Row::Add => {}
        }
        let text = item.route_text();
        self.say(format!("{name} {text}"), "");
        self.changed();
    }

    fn add_pair(&mut self) {
        let Some(m) = self.current_mut() else { return };
        if m.add_pair() {
            let (a, b) = (m.pairs * 2 - 1, m.pairs * 2);
            let name = m.name.clone();
            self.say(
                format!("Added channels {a} {b} to {name}"),
                "press a number on a source to send it there",
            );
            self.changed();
        } else {
            self.say(format!("{MAX_PAIRS} pairs is the most a mix can have"), "");
        }
    }

    fn take_off(&mut self) {
        let mix = self.mix;
        if mix >= self.setup.mixes.len() {
            return;
        }
        match self.focus {
            Focus::Sources => match self.selected_source_row() {
                Some(Row::Item(i)) => {
                    let s = self.setup.mixes[mix].sources.remove(i);
                    self.open_source = None;
                    self.say(format!("Took {} off", s.name), "");
                    self.changed();
                }
                Some(Row::Side(i, right)) => {
                    let s = &mut self.setup.mixes[mix].sources[i];
                    if right {
                        s.right.clear()
                    } else {
                        s.left.clear()
                    }
                    let t = format!(
                        "{} {} side goes nowhere now",
                        s.name,
                        if right { "right" } else { "left" }
                    );
                    self.say(t, "");
                    self.changed();
                }
                _ => {}
            },
            Focus::Listen => match self.selected_listen_row() {
                Some(Row::Item(i)) => {
                    let l = self.setup.mixes[mix].listen.remove(i);
                    self.open_listen = None;
                    self.say(format!("You no longer hear this mix on {}", l.name), "");
                    self.changed();
                }
                Some(Row::Side(i, right)) => {
                    let l = &mut self.setup.mixes[mix].listen[i];
                    if right {
                        l.right.clear()
                    } else {
                        l.left.clear()
                    }
                    self.changed();
                }
                _ => {}
            },
            Focus::Channels => {
                let m = &mut self.setup.mixes[mix];
                let last = m.pairs;
                if m.remove_pair() {
                    self.say(
                        format!("Took channels {} {} off", last * 2 - 1, last * 2),
                        "the last pair goes first",
                    );
                    self.changed();
                } else {
                    self.say("A mix keeps at least one pair", "");
                }
            }
            Focus::Mixes => self.dialog = Some(Dialog::DeleteMix),
        }
    }

    fn toggle_mix(&mut self) {
        let Some(m) = self.current_mut() else { return };
        m.on = !m.on;
        let (name, on) = (m.name.clone(), m.on);
        if on {
            self.say(format!("{name} is on"), "");
        } else {
            self.say(
                format!("{name} is off"),
                "apps sent to it fall back to your sound settings",
            );
        }
        self.changed();
    }

    fn toggle_tracks(&mut self) {
        let Some(m) = self.current_mut() else { return };
        m.separate_tracks = !m.separate_tracks;
        let (name, on, pairs) = (m.name.clone(), m.separate_tracks, m.pairs);
        let more = if pairs < 2 {
            "it matters once the mix has 2 pairs or more"
        } else if on {
            "recording apps get each pair on its own tracks; calls hear all pairs mixed"
        } else {
            "calls hear only 1 2"
        };
        self.say(
            format!(
                "Separate tracks {} for {name}",
                if on { "on" } else { "off" }
            ),
            more,
        );
        self.changed();
    }

    fn toggle_on(&mut self) {
        match self.focus {
            Focus::Mixes => self.toggle_mix(),
            Focus::Sources => {
                let Some(Row::Item(i) | Row::Side(i, _)) = self.selected_source_row() else {
                    return;
                };
                let s = &mut self.setup.mixes[self.mix].sources[i];
                s.on = !s.on;
                let t = format!("{} is {}", s.name, if s.on { "on" } else { "off" });
                self.say(t, "");
                self.changed();
            }
            Focus::Listen => {
                let Some(Row::Item(i) | Row::Side(i, _)) = self.selected_listen_row() else {
                    return;
                };
                let l = &mut self.setup.mixes[self.mix].listen[i];
                l.on = !l.on;
                let t = format!("{} is {}", l.name, if l.on { "on" } else { "off" });
                self.say(t, "");
                self.changed();
            }
            Focus::Channels => {}
        }
    }

    fn toggle_mute(&mut self) {
        match self.focus {
            Focus::Sources => {
                let Some(Row::Item(i) | Row::Side(i, _)) = self.selected_source_row() else {
                    return;
                };
                let s = &mut self.setup.mixes[self.mix].sources[i];
                s.mute = !s.mute;
                let t = format!("{} {}", s.name, if s.mute { "muted" } else { "unmuted" });
                self.say(t, "");
                self.changed();
            }
            Focus::Listen => {
                let Some(Row::Item(i) | Row::Side(i, _)) = self.selected_listen_row() else {
                    return;
                };
                let l = &mut self.setup.mixes[self.mix].listen[i];
                l.mute = !l.mute;
                let t = format!("{} {}", l.name, if l.mute { "muted" } else { "unmuted" });
                self.say(t, "");
                self.changed();
            }
            _ => {}
        }
    }

    fn volume(&mut self, delta: i16) {
        let step = |v: &mut u8| {
            *v = (*v as i16 + delta).clamp(0, MAX_VOLUME as i16) as u8;
            *v
        };
        let msg = match self.focus {
            Focus::Mixes | Focus::Channels => {
                let Some(m) = self.current_mut() else { return };
                let v = step(&mut m.volume);
                format!("{} at {v}%", m.name)
            }
            Focus::Sources => {
                let Some(Row::Item(i) | Row::Side(i, _)) = self.selected_source_row() else {
                    return;
                };
                let s = &mut self.setup.mixes[self.mix].sources[i];
                let v = step(&mut s.volume);
                format!("{} at {v}%", s.name)
            }
            Focus::Listen => {
                let Some(Row::Item(i) | Row::Side(i, _)) = self.selected_listen_row() else {
                    return;
                };
                let l = &mut self.setup.mixes[self.mix].listen[i];
                let v = step(&mut l.volume);
                format!("{} at {v}%", l.name)
            }
        };
        self.say(msg, "");
        self.changed();
    }

    // ----- dialogs --------------------------------------------------------

    /// Apps playing right now, and devices and other mixes, for "add source".
    pub fn source_choices(&self) -> (Vec<Pick>, Vec<Pick>) {
        let g = &self.snap.graph;
        let Some(m) = self.current() else {
            return (vec![], vec![]);
        };
        let mut apps: Vec<Pick> = vec![];
        for n in g.nodes.values() {
            if !n.is_stream_out() || n.ours || n.name.starts_with(setup::NODE_PREFIX) {
                continue;
            }
            let key = if n.app.is_empty() {
                n.name.clone()
            } else {
                n.app.clone()
            };
            if apps.iter().any(|a| a.match_name == key)
                || m.sources.iter().any(|s| s.match_name == key)
            {
                continue;
            }
            apps.push(Pick {
                label: key.clone(),
                what: String::new(),
                match_name: key,
                by: MatchBy::App,
            });
        }
        apps.sort_by_key(|a| a.label.to_lowercase());
        let mut devices: Vec<Pick> = vec![];
        let mut nodes: Vec<&Node> = g.nodes.values().collect();
        nodes.sort_by_key(|n| n.label().to_lowercase());
        for n in nodes {
            if n.name == m.node_name() || m.sources.iter().any(|s| s.match_name == n.name) {
                continue;
            }
            let what = if crate::graph::is_mix_node(&n.name) {
                "mix"
            } else if n.name.starts_with(setup::NODE_PREFIX) {
                continue;
            } else if n.is_source() {
                if n.class == "Audio/Source/Virtual" {
                    "virtual mic"
                } else {
                    "mic or line in"
                }
            } else {
                continue;
            };
            devices.push(Pick {
                label: n.label().to_string(),
                what: what.into(),
                match_name: n.name.clone(),
                by: MatchBy::Device,
            });
        }
        (apps, devices)
    }

    pub fn output_choices(&self) -> Vec<Pick> {
        let g = &self.snap.graph;
        let Some(m) = self.current() else {
            return vec![];
        };
        let mut v: Vec<Pick> = g
            .nodes
            .values()
            .filter(|n| {
                n.is_sink()
                    && n.name != m.node_name()
                    && !m.listen.iter().any(|l| l.output == n.name)
            })
            .filter(|n| {
                !n.name.starts_with(setup::NODE_PREFIX) || crate::graph::is_mix_node(&n.name)
            })
            .map(|n| Pick {
                label: n.label().to_string(),
                what: if crate::graph::is_mix_node(&n.name) {
                    "mix".into()
                } else {
                    String::new()
                },
                match_name: n.name.clone(),
                by: MatchBy::Device,
            })
            .collect();
        v.sort_by_key(|p| (p.what.clone(), p.label.to_lowercase()));
        v
    }

    fn open_add_source(&mut self) {
        if self.current().is_none() {
            self.say("Make a mix first", "press n");
            return;
        }
        let (apps, devices) = self.source_choices();
        self.dialog = Some(Dialog::AddSource {
            apps,
            devices,
            sel: 0,
        });
    }

    fn open_add_output(&mut self) {
        if self.current().is_none() {
            self.say("Make a mix first", "press n");
            return;
        }
        let outputs = self.output_choices();
        self.dialog = Some(Dialog::AddOutput { outputs, sel: 0 });
    }

    fn dialog_key(&mut self, k: KeyEvent) {
        let Some(d) = self.dialog.take() else { return };
        let keep = |s: &mut App, d: Dialog| s.dialog = Some(d);
        match d {
            Dialog::Help => {}
            Dialog::Close => match k.code {
                KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('q') => self.quit = true,
                KeyCode::Esc | KeyCode::Char('n') => {}
                _ => keep(self, Dialog::Close),
            },
            Dialog::Reset => match k.code {
                KeyCode::Char('y') => self.reset(),
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('n') => {
                    self.say("Nothing was reset", "")
                }
                _ => keep(self, Dialog::Reset),
            },
            Dialog::DeleteMix => match k.code {
                KeyCode::Char('y') => {
                    if self.mix < self.setup.mixes.len() {
                        let m = self.setup.mixes.remove(self.mix);
                        self.select_mix(self.mix.min(self.setup.mixes.len().saturating_sub(1)));
                        self.cur[Focus::Mixes.index()] = self.mix;
                        self.say(format!("Deleted {}", m.name), "");
                        self.changed();
                    }
                }
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('n') => {}
                _ => keep(self, Dialog::DeleteMix),
            },
            Dialog::AddSource { apps, devices, sel } => {
                let total = apps.len() + devices.len();
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Up => keep(
                        self,
                        Dialog::AddSource {
                            apps,
                            devices,
                            sel: sel.saturating_sub(1),
                        },
                    ),
                    KeyCode::Down => {
                        let sel = (sel + 1).min(total.saturating_sub(1));
                        keep(self, Dialog::AddSource { apps, devices, sel })
                    }
                    KeyCode::Enter if total > 0 => {
                        let p = if sel < apps.len() {
                            apps[sel].clone()
                        } else {
                            devices[sel - apps.len()].clone()
                        };
                        self.add_source(p);
                    }
                    _ => keep(self, Dialog::AddSource { apps, devices, sel }),
                }
            }
            Dialog::AddOutput { outputs, sel } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Up => keep(
                    self,
                    Dialog::AddOutput {
                        outputs,
                        sel: sel.saturating_sub(1),
                    },
                ),
                KeyCode::Down => {
                    let sel = (sel + 1).min(outputs.len().saturating_sub(1));
                    keep(self, Dialog::AddOutput { outputs, sel })
                }
                KeyCode::Enter if !outputs.is_empty() => {
                    let p = outputs[sel].clone();
                    if let Some(m) = self.current_mut() {
                        m.listen.push(Listen::new(&p.label, &p.match_name));
                        let name = m.name.clone();
                        self.say(
                            format!("You hear {name} on {} now", p.label),
                            "on channels 1 2",
                        );
                        self.changed();
                    }
                }
                _ => keep(self, Dialog::AddOutput { outputs, sel }),
            },
            Dialog::NewMix { mut name, template } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Up => keep(
                    self,
                    Dialog::NewMix {
                        name,
                        template: template.saturating_sub(1),
                    },
                ),
                KeyCode::Down | KeyCode::Tab => keep(
                    self,
                    Dialog::NewMix {
                        name,
                        template: (template + 1).min(TEMPLATES.len() - 1),
                    },
                ),
                KeyCode::Backspace => {
                    name.pop();
                    keep(self, Dialog::NewMix { name, template })
                }
                KeyCode::Enter => {
                    if name.trim().is_empty() {
                        keep(self, Dialog::NewMix { name, template });
                    } else {
                        self.new_mix(name.trim(), template);
                    }
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                    if name.chars().count() < 30 {
                        name.push(c);
                    }
                    keep(self, Dialog::NewMix { name, template })
                }
                _ => keep(self, Dialog::NewMix { name, template }),
            },
            Dialog::Rename { mut name } => match k.code {
                KeyCode::Esc => {}
                KeyCode::Backspace => {
                    name.pop();
                    keep(self, Dialog::Rename { name })
                }
                KeyCode::Enter if !name.trim().is_empty() => {
                    if let Some(m) = self.current_mut() {
                        m.name = name.trim().to_string();
                        self.say(
                            "Renamed",
                            "its PipeWire name stays the same, so apps keep finding it",
                        );
                        self.changed();
                    }
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                    if name.chars().count() < 30 {
                        name.push(c);
                    }
                    keep(self, Dialog::Rename { name })
                }
                _ => keep(self, Dialog::Rename { name }),
            },
        }
    }

    fn add_source(&mut self, p: Pick) {
        let Some(m) = self.current_mut() else { return };
        let mut s = Source::new(&p.label, &p.match_name, p.by);
        if m.kind == MixKind::Mic && p.by == MatchBy::App {
            s.volume = MIC_MIX_APP_VOLUME;
        }
        let vol = s.volume;
        m.sources.push(s);
        let name = m.name.clone();
        let idx = m.sources.len() - 1;
        self.focus = Focus::Sources;
        self.cur[Focus::Sources.index()] = self
            .source_rows()
            .iter()
            .position(|r| *r == Row::Item(idx))
            .unwrap_or(0);
        let extra = if vol != 100 {
            format!(" at {vol}%")
        } else {
            String::new()
        };
        self.say(
            format!("Added {}{extra} to {name}", p.label),
            "It goes to 1 2. Press a number to move it.",
        );
        self.changed();
    }

    pub fn new_mix(&mut self, name: &str, template: usize) {
        let id = self.setup.new_mix_id(name);
        let g = &self.snap.graph;
        let mut m = match template {
            1 => {
                let mut m = Mix::new(name, &id, MixKind::Mic);
                let mic = g
                    .default_source
                    .as_ref()
                    .and_then(|n| g.node_by_name(n))
                    .filter(|n| !n.name.starts_with(setup::NODE_PREFIX));
                if let Some(n) = mic {
                    m.sources
                        .push(Source::new(n.label(), &n.name, MatchBy::Device));
                }
                m
            }
            0 => {
                let mut m = Mix::new(name, &id, MixKind::Output);
                let out = g
                    .default_sink
                    .as_ref()
                    .and_then(|n| g.node_by_name(n))
                    .filter(|n| !n.name.starts_with(setup::NODE_PREFIX));
                if let Some(n) = out {
                    m.listen.push(Listen::new(n.label(), &n.name));
                }
                m
            }
            _ => Mix::new(name, &id, MixKind::Output),
        };
        m.on = true;
        self.setup.mixes.push(m);
        let i = self.setup.mixes.len() - 1;
        self.select_mix(i);
        self.cur[Focus::Mixes.index()] = i;
        self.focus = Focus::Sources;
        let hint = match template {
            1 => "Calls can pick it as their mic. Press a to add music.",
            0 => "Press a to add apps. Apps can also pick it as their output.",
            _ => "Press a to add a source.",
        };
        self.say(format!("Made {name}"), hint);
        self.changed();
    }

    fn reset(&mut self) {
        self.setup = Setup::default();
        self.select_mix(0);
        self.cur = [0; 4];
        self.focus = Focus::Mixes;
        self.apply = true;
        self.fix_defaults = true;
        self.saved = match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
        self.say("Everything was reset.", "Tsunagi starts empty next time.");
    }
}

/// Opens the screen. Returns when the user closes it.
pub fn run(path: &Path, opts: Options) -> anyhow::Result<()> {
    let setup = setup::load(path).map_err(|e| {
        anyhow::anyhow!(
            "{e}\nYour setup file couldn't be read, so Tsunagi didn't change anything.\n\
             Fix the file, or run tsunagi --reset to start over."
        )
    })?;
    crate::stop_signal::install();
    let engine = Engine::start(opts)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut ready = false;
    let mut first: Option<Snapshot> = None;
    while Instant::now() < deadline && !ready {
        match engine.wait(Duration::from_millis(100)) {
            Some(Event::Ready { other_instance }) => {
                if other_instance {
                    anyhow::bail!("Tsunagi is already open in another window.");
                }
                ready = true;
            }
            Some(Event::Graph(s)) => first = Some(s),
            Some(Event::Stopped) => anyhow::bail!("PipeWire went away"),
            _ => {}
        }
    }
    if !ready {
        anyhow::bail!("PipeWire didn't answer");
    }

    let mut app = App::new(setup, path.to_path_buf());
    if let Some(s) = first {
        app.snap = s;
    }
    let mut terminal = ratatui::init();
    let result = main_loop(&mut terminal, &mut app, &engine);
    let _ = ratatui::try_restore();
    engine.stop();
    result
}

/// Reads keys on its own thread, so a terminal that went away can't stop
/// the main loop from noticing it should quit.
fn spawn_input() -> std::sync::mpsc::Receiver<Option<KeyEvent>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        loop {
            match event::read() {
                Ok(TermEvent::Key(k)) => {
                    if tx.send(Some(k)).is_err() {
                        return;
                    }
                }
                Ok(_) => {
                    // A resize or similar: wake the loop so it redraws.
                    let _ = tx.send(None);
                }
                Err(_) => return,
            }
        }
    });
    rx
}

fn main_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    engine: &Engine,
) -> anyhow::Result<()> {
    let keys = spawn_input();
    loop {
        if app.apply {
            app.apply = false;
            engine.send(Cmd::Apply(app.setup.clone()));
        }
        if app.fix_defaults {
            app.fix_defaults = false;
            engine.send(Cmd::FixDefaults);
        }
        while let Ok(ev) = engine.events.try_recv() {
            match ev {
                Event::Graph(s) => app.snap = s,
                Event::Levels(l) => app.on_levels(l),
                Event::Problem(p) => app.status = (p, String::new()),
                Event::DefaultsFixed(msgs) => {
                    if !msgs.is_empty() {
                        app.status.1 = msgs.join(". ");
                    }
                }
                Event::Stopped => return Err(anyhow::anyhow!("PipeWire went away")),
                Event::Ready { .. } => {}
            }
        }
        if app.quit || crate::stop_signal::asked() {
            return Ok(());
        }
        let drawn = terminal.draw(|f| {
            let area = f.area();
            let c = draw::draw(app, area.width, area.height);
            c.render(area, f.buffer_mut());
        });
        if drawn.is_err() {
            // The terminal is gone: quit and clean up.
            return Ok(());
        }
        match keys.recv_timeout(Duration::from_millis(40)) {
            Ok(Some(k)) => {
                app.key(k);
                // Take any keys typed at the same time before drawing again.
                while let Ok(Some(k)) = keys.try_recv() {
                    app.key(k);
                }
            }
            Ok(None) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}
