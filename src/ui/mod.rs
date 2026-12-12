//! The screen: what's selected, what each key does, and the main loop.

pub mod canvas;
pub mod draw;
mod rec;
#[cfg(test)]
mod tests;

use crate::engine::{Cmd, Engine, Event, Options, Snapshot};
use crate::graph::Node;
use crate::setup::{
    self, Listen, MAX_BALANCE, MAX_PAIRS, MAX_VOLUME, MatchBy, Mix, MixKind, Setup, Sides, Source,
    Strip,
};
use crossterm::event::{self, Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Apps added to a mic mix start this quiet, so music sits under your voice.
pub const MIC_MIX_APP_VOLUME: u8 = 30;
/// How long after the last change the setup file is written. Holding a
/// volume key then writes the file once, not on every step.
const SAVE_AFTER: Duration = Duration::from_millis(500);
/// How many level readings each meter keeps for its little graph.
const METER_HISTORY: usize = 5;
/// The second half of the status line while the cursor is on a row's channels.
const PICK_HINT: &str = "⏎ picks channels";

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
    /// Volume, mute and on/off of an opened item.
    Level(usize),
    /// Left and right balance of an opened item.
    Balance(usize),
    /// The Record row in Listen on.
    Record,
    /// The "+ add" row.
    Add,
}

impl Row {
    /// The source or output this row belongs to.
    pub fn item(self) -> Option<usize> {
        match self {
            Row::Item(i) | Row::Side(i, _) | Row::Level(i) | Row::Balance(i) => Some(i),
            Row::Record | Row::Add => None,
        }
    }
}

/// Rows of an item: the item itself, then when it's opened its volume,
/// balance, and left and right sides.
fn item_rows(v: &mut Vec<Row>, i: usize, open: bool) {
    v.push(Row::Item(i));
    if open {
        v.push(Row::Level(i));
        v.push(Row::Balance(i));
        v.push(Row::Side(i, false));
        v.push(Row::Side(i, true));
    }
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
    /// Keys & settings. `sel` is the setting the cursor is on (0 highlight,
    /// 1 record folder, 2 record format); `edit` holds the folder while
    /// it's being typed.
    Help {
        sel: usize,
        edit: Option<String>,
    },
    AddSource {
        apps: Vec<Pick>,
        devices: Vec<Pick>,
        sel: usize,
    },
    AddOutput {
        outputs: Vec<Pick>,
        sel: usize,
    },
    /// `row`: 0 the name, 1 output, 2 mic, 3 start empty, 4 your devices.
    NewMix {
        name: String,
        mic: bool,
        devices: bool,
        row: usize,
    },
    /// Switch a mix between an output and a mic. Cancel is picked first.
    SwitchKind {
        yes: bool,
    },
    /// The channel list of one source (`src`) or output, opened from its
    /// channels. Changes show right away; esc puts `before` back.
    Route {
        src: bool,
        item: usize,
        sel: usize,
        sides: bool,
        before: (Vec<u8>, Vec<u8>),
    },
    Rename {
        name: String,
    },
    /// `yes` is true when the button that goes ahead is picked.
    DeleteMix {
        yes: bool,
    },
    Close {
        yes: bool,
    },
    Reset {
        yes: bool,
    },
    /// What goes into a pair and what hears it, as a list to tick.
    Pair {
        pair: u8,
        sel: usize,
    },
    /// The box before recording. `sel`: 0 the mono tick, 1 the mixed
    /// file tick, 2 the buttons (`yes` = Start recording).
    Record {
        sel: usize,
        yes: bool,
    },
    /// Stop recording? Keep going is picked first.
    StopRec {
        yes: bool,
    },
}

/// A line in the channel list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RouteLine {
    /// A heading: 0 pairs, 1 left side, 2 right side.
    Head(u8),
    Blank,
    Pair(u8),
    /// One channel for one side (false = left).
    Side(bool, u8),
    AddPair,
    /// Switches between pairs and single channels.
    Switch,
}

impl RouteLine {
    pub fn pickable(self) -> bool {
        !matches!(self, RouteLine::Head(_) | RouteLine::Blank)
    }
}

/// The lines of the channel list for a mix with `pairs` pairs.
pub fn route_lines(pairs: u8, sides: bool) -> Vec<RouteLine> {
    let mut v = vec![];
    if sides {
        v.push(RouteLine::Head(1));
        v.extend((1..=pairs).map(|p| RouteLine::Side(false, p * 2 - 1)));
        v.push(RouteLine::Blank);
        v.push(RouteLine::Head(2));
        v.extend((1..=pairs).map(|p| RouteLine::Side(true, p * 2)));
        v.push(RouteLine::Blank);
    } else {
        v.push(RouteLine::Head(0));
        v.extend((1..=pairs).map(RouteLine::Pair));
        v.push(RouteLine::Blank);
        if pairs < MAX_PAIRS {
            v.push(RouteLine::AddPair);
        }
    }
    v.push(RouteLine::Switch);
    v
}

/// What a key does in a dialog with two buttons.
enum Answer {
    Yes,
    No,
    /// Still open, with this button picked (true = the one that goes ahead).
    Pick(bool),
}

/// Keys for a two-button dialog: ←→ or tab move between the buttons, ⏎
/// picks the highlighted one, y goes ahead, n or esc cancels. q closes the
/// Close dialog too, since q is how it was opened.
fn button(k: &KeyEvent, yes: bool) -> Answer {
    match k.code {
        KeyCode::Left
        | KeyCode::Right
        | KeyCode::Tab
        | KeyCode::BackTab
        | KeyCode::Char('h')
        | KeyCode::Char('l') => Answer::Pick(!yes),
        KeyCode::Enter if yes => Answer::Yes,
        KeyCode::Enter => Answer::No,
        KeyCode::Char('y') => Answer::Yes,
        KeyCode::Esc | KeyCode::Char('n') => Answer::No,
        _ => Answer::Pick(yes),
    }
}

/// "center", "30% left", "left only".
pub fn balance_text(b: i8) -> String {
    match b {
        0 => "balance in the middle".into(),
        -100 => "left only".into(),
        100 => "right only".into(),
        b if b < 0 => format!("balance {}% left", -(b as i16)),
        b => format!("balance {b}% right"),
    }
}

/// True when any of these channels is in the pair.
pub fn feeds_pair<'a>(mut chans: impl Iterator<Item = &'a u8>, pair: u8) -> bool {
    let (a, b) = (pair * 2 - 1, pair * 2);
    chans.any(|c| *c == a || *c == b)
}

/// A pair that has sources going into it but that nothing can hear: no
/// output in Listen on hears it, and calls and other apps get only 1 2
/// (unless separate tracks is on).
pub fn pair_unheard(m: &Mix, pair: u8) -> bool {
    if pair == 1 || m.separate_tracks {
        return false;
    }
    let fed = m
        .sources
        .iter()
        .any(|s| s.strip.on && feeds_pair(s.strip.left.iter().chain(&s.strip.right), pair));
    let heard = m
        .listen
        .iter()
        .any(|o| o.strip.on && feeds_pair(o.strip.left.iter().chain(&o.strip.right), pair));
    fed && !heard
}

/// A mic or line in: a device source that isn't one of our mixes. When it's
/// unplugged, its PipeWire name still says what it was.
fn is_mic(g: &crate::graph::Graph, s: &Source) -> bool {
    if s.by != MatchBy::Device || crate::graph::is_mix_node(&s.match_name) {
        return false;
    }
    match g.node_by_name(&s.match_name) {
        Some(n) => n.is_source() && !n.name.starts_with(setup::NODE_PREFIX),
        None => s.match_name.contains("_input."),
    }
}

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
    /// The cursor is on the channels of the selected source or output,
    /// not its name.
    pub chan: bool,
    pub details: bool,
    pub dialog: Option<Dialog>,
    pub status: (String, String),
    pub saved: Result<(), String>,
    /// When the setup file should be written next, if it has changes.
    save_at: Option<Instant>,
    pub quit: bool,
    /// The setup changed and the engine should hear about it.
    pub apply: bool,
    /// Reset asked to move defaults off our mixes.
    pub fix_defaults: bool,
    /// The recording going on, if any.
    pub rec: Option<rec::RecState>,
    /// Ticks in the record box (kept while Tsunagi is open).
    pub rec_mono: bool,
    pub rec_mixed: bool,
    /// Things for the engine that aren't a new setup (start or stop recording).
    pub cmds: Vec<Cmd>,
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
            chan: false,
            details: false,
            dialog: None,
            status,
            saved: Ok(()),
            save_at: None,
            quit: false,
            apply: true,
            fix_defaults: false,
            rec: None,
            rec_mono: true,
            rec_mixed: false,
            cmds: vec![],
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
                item_rows(&mut v, i, self.open_source == Some(i));
            }
            v.push(Row::Add);
        }
        v
    }

    pub fn listen_rows(&self) -> Vec<Row> {
        let mut v = vec![];
        if let Some(m) = self.current() {
            for i in 0..m.listen.len() {
                item_rows(&mut v, i, self.open_listen == Some(i));
            }
            v.push(Row::Record);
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

    /// Takes new meter levels. Returns true when the meters on screen look
    /// different, so the screen is only drawn again when it changes.
    pub fn on_levels(&mut self, l: HashMap<String, f32>) -> bool {
        for (k, v) in l {
            let e = self.pending.entry(k).or_insert(0.0);
            *e = e.max(v);
        }
        if self.last_push.elapsed() < Duration::from_millis(120) {
            return false;
        }
        self.last_push = Instant::now();
        // Forget meters that are gone (a source taken off or turned off).
        let pending = &self.pending;
        let before = self.levels.len();
        self.levels.retain(|k, _| pending.contains_key(k));
        let mut moved = self.levels.len() != before;
        for (k, v) in self.pending.drain() {
            let h = self.levels.entry(k).or_default();
            // A full meter that has shown the same level all along (silence)
            // looks the same after one more of it.
            moved |= !(h.len() == METER_HISTORY && h.iter().all(|x| *x == v));
            h.push_back(v);
            while h.len() > METER_HISTORY {
                h.pop_front();
            }
        }
        moved
    }

    // ----- changes --------------------------------------------------------

    /// Tells the engine right away, and saves the file a moment later.
    /// Called after every change.
    fn changed(&mut self) {
        self.save_at = Some(Instant::now() + SAVE_AFTER);
        self.apply = true;
    }

    /// Writes the setup file once the pause after the last change is over.
    /// Returns true when it wrote (the screen shows if that failed).
    pub fn save_if_due(&mut self) -> bool {
        if self.save_at.is_some_and(|t| Instant::now() >= t) {
            self.save_now();
            return true;
        }
        false
    }

    /// Writes the setup file now if it has changes (when closing).
    pub fn save_now(&mut self) {
        if self.save_at.take().is_some() {
            self.saved = setup::save(&self.path, &self.setup);
        }
    }

    fn say(&mut self, main: impl Into<String>, rest: impl Into<String>) {
        self.status = (main.into(), rest.into());
    }

    fn select_mix(&mut self, i: usize) {
        self.mix = i;
        self.open_source = None;
        self.open_listen = None;
        self.chan = false;
        self.cur[Focus::Sources.index()] = 0;
        self.cur[Focus::Channels.index()] = 0;
        self.cur[Focus::Listen.index()] = 0;
    }

    pub fn key(&mut self, k: KeyEvent) {
        self.key_inner(k);
        // The "goes to … ⏎ picks channels" line only makes sense while the
        // cursor is on the channels, so it goes when the cursor leaves.
        if self.dialog.is_none() && !self.on_chan() && self.status.1 == PICK_HINT {
            self.status = (String::new(), String::new());
        }
    }

    fn key_inner(&mut self, k: KeyEvent) {
        if k.kind == KeyEventKind::Release {
            return;
        }
        if k.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(k.code, KeyCode::Char('c') | KeyCode::Char('q'))
        {
            self.dialog = Some(Dialog::Close { yes: true });
            return;
        }
        if self.dialog.is_some() {
            self.dialog_key(k);
            return;
        }
        let n = self.rows_in(self.focus);
        let f = self.focus.index();
        let fine = k.modifiers.contains(KeyModifiers::SHIFT);
        if self.on_level_row() {
            match k.code {
                KeyCode::Left | KeyCode::Char('h') => {
                    return self.volume(if fine { -1 } else { -5 });
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    return self.volume(if fine { 1 } else { 5 });
                }
                KeyCode::Char('H') => return self.volume(-1),
                KeyCode::Char('L') => return self.volume(1),
                _ => {}
            }
        }
        if self.on_balance_row() {
            match k.code {
                KeyCode::Left | KeyCode::Char('h') => {
                    return self.balance(if fine { -1 } else { -5 });
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    return self.balance(if fine { 1 } else { 5 });
                }
                KeyCode::Char('H') => return self.balance(-1),
                KeyCode::Char('L') => return self.balance(1),
                KeyCode::Char('b') => return self.center_balance(),
                _ => {}
            }
        }
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.cur[f] = self.row(self.focus).saturating_sub(1);
                if self.focus == Focus::Mixes && self.cur[f] < self.setup.mixes.len() {
                    self.select_mix(self.cur[f]);
                }
                self.keep_chan();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.cur[f] = (self.row(self.focus) + 1).min(n.saturating_sub(1));
                if self.focus == Focus::Mixes && self.cur[f] < self.setup.mixes.len() {
                    self.select_mix(self.cur[f]);
                }
                self.keep_chan();
            }
            KeyCode::Tab => {
                self.chan = false;
                self.move_focus(true);
            }
            KeyCode::BackTab => {
                self.chan = false;
                self.move_focus(false);
            }
            // → goes from a name onto its channels, then on to the next
            // column; ← comes back the same way.
            KeyCode::Right | KeyCode::Char('l') => {
                if !self.chan && self.can_chan() {
                    self.chan = true;
                    self.say_route();
                } else {
                    self.chan = false;
                    self.move_focus(true);
                }
            }
            KeyCode::Left | KeyCode::Char('h') => {
                if self.on_chan() {
                    self.chan = false;
                } else {
                    self.chan = false;
                    self.move_focus(false);
                    if self.can_chan() {
                        self.chan = true;
                        self.say_route();
                    }
                }
            }
            KeyCode::Enter if self.on_chan() => self.open_route(),
            KeyCode::Enter => self.enter(),
            KeyCode::Esc => {
                self.chan = false;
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
            KeyCode::Char('?') => self.dialog = Some(Dialog::Help { sel: 0, edit: None }),
            KeyCode::Char('q') => self.dialog = Some(Dialog::Close { yes: true }),
            KeyCode::Char('R') => {
                if self.rec.is_some() {
                    self.say("Stop recording first", "r stops it");
                } else {
                    self.dialog = Some(Dialog::Reset { yes: false });
                }
            }
            KeyCode::Char('r') => self.record_key(),
            KeyCode::Char('i') => self.details = !self.details,
            KeyCode::Char('n') => self.open_new_mix(),
            KeyCode::Char('s') if self.current().is_some() => {
                if self.recording_here() {
                    self.stop_first();
                } else if self.details {
                    self.dialog = Some(Dialog::SwitchKind { yes: false });
                } else {
                    self.say(
                        "s switches a mix between output and mic",
                        "in the details view: press i first",
                    );
                }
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
                if self.recording_here() {
                    self.stop_first();
                } else if self.current().is_some() {
                    self.dialog = Some(Dialog::DeleteMix { yes: false });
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
            // Shift with - or + steps by 1. Most terminals send _ for
            // shift and -, and + for shift and =.
            KeyCode::Char('_') => self.volume(-1),
            KeyCode::Char('+') => self.volume(1),
            KeyCode::Char('-') => self.volume(if fine { -1 } else { -5 }),
            KeyCode::Char('=') => self.volume(if fine { 1 } else { 5 }),
            // On the channels, x would take the whole source off, which
            // isn't what the cursor shows, so it does nothing there.
            KeyCode::Char('x') | KeyCode::Delete | KeyCode::Backspace if !self.on_chan() => {
                self.take_off()
            }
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

    fn open_new_mix(&mut self) {
        self.dialog = Some(Dialog::NewMix {
            name: self.next_mix_name(),
            mic: false,
            devices: true,
            row: 0,
        });
    }

    /// The selected row is a whole source, or an output that isn't opened
    /// (an opened output shows its left and right lines instead).
    fn can_chan(&self) -> bool {
        match self.selected_item_row() {
            Some((Row::Item(_), true)) => true,
            Some((Row::Item(i), false)) => self.open_listen != Some(i),
            _ => false,
        }
    }

    /// The cursor is on the channels of a source or output.
    pub fn on_chan(&self) -> bool {
        self.chan && self.can_chan()
    }

    /// After ↑↓: stay on the channels if the new row has them.
    fn keep_chan(&mut self) {
        if !self.can_chan() {
            self.chan = false;
        }
    }

    /// "USB Mic goes to 3 4" for the selected row.
    fn say_route(&mut self) {
        let Some((row, is_src)) = self.selected_item_row() else {
            return;
        };
        let Some(i) = row.item() else { return };
        let Some(m) = self.current() else { return };
        let t = if is_src {
            m.sources
                .get(i)
                .map(|s| format!("{} goes to {}", s.name, s.strip.route_text()))
        } else {
            m.listen
                .get(i)
                .map(|o| format!("{} hears {}", o.name, o.strip.route_text()))
        };
        if let Some(t) = t {
            self.say(t, PICK_HINT);
        }
    }

    fn open_route(&mut self) {
        let Some((row, src)) = self.selected_item_row() else {
            return;
        };
        let Some(item) = row.item() else { return };
        let Some(m) = self.current() else { return };
        let strip = if src {
            m.sources.get(item).map(|s| &s.strip)
        } else {
            m.listen.get(item).map(|o| &o.strip)
        };
        let Some(strip) = strip else { return };
        let before = (strip.left.clone(), strip.right.clone());
        // Start on the first pair it uses, or 1 2.
        let first = strip.pairs().first().copied().unwrap_or(1);
        let sel = (first as usize).saturating_sub(1);
        self.dialog = Some(Dialog::Route {
            src,
            item,
            sel,
            sides: false,
            before,
        });
    }

    /// The strip and name of a source or output, by index.
    fn strip_at(&mut self, src: bool, item: usize) -> Option<(&mut Strip, String)> {
        let m = self.setup.mixes.get_mut(self.mix)?;
        if src {
            let s = m.sources.get_mut(item)?;
            Some((&mut s.strip, s.name.clone()))
        } else {
            let o = m.listen.get_mut(item)?;
            Some((&mut o.strip, o.name.clone()))
        }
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
                    self.open_new_mix();
                } else {
                    self.focus = Focus::Sources;
                }
            }
            Focus::Sources => match self.selected_source_row() {
                Some(r @ (Row::Item(_) | Row::Side(..) | Row::Level(_) | Row::Balance(_))) => {
                    let i = r.item().unwrap_or(0);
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
                Some(Row::Record) | None => {}
            },
            Focus::Channels => {
                if let Some(m) = self.current() {
                    let row = self.row(Focus::Channels);
                    if row >= m.pairs as usize {
                        self.add_pair();
                    } else {
                        self.dialog = Some(Dialog::Pair {
                            pair: row as u8 + 1,
                            sel: 0,
                        });
                    }
                }
            }
            Focus::Listen => match self.selected_listen_row() {
                Some(r @ (Row::Item(_) | Row::Side(..) | Row::Level(_) | Row::Balance(_))) => {
                    let i = r.item().unwrap_or(0);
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
                Some(Row::Record) => self.open_record(),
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
        let Some((row, is_src)) = self.selected_item_row() else {
            self.say(
                "Pick a source or an output first",
                "then press a channel number",
            );
            return;
        };
        let Some(i) = row.item() else { return };
        let Some((strip, name)) = self.strip_mut() else {
            return;
        };
        match row {
            Row::Side(_, right) => strip.toggle_side(right, ch),
            _ => strip.toggle_pair(pair),
        }
        let text = strip.route_text();
        let verb = if is_src { "now goes to" } else { "now hears" };
        let hint = if is_src {
            self.unheard_hint(i)
        } else {
            String::new()
        };
        self.say(format!("{name} {verb} {text}"), hint);
        self.changed();
        self.check_feedback();
    }

    /// "Nothing hears 3 4 yet…" when a source goes to a pair nobody hears.
    fn unheard_hint(&self, source: usize) -> String {
        let Some(m) = self.current() else {
            return String::new();
        };
        let Some(s) = m.sources.get(source) else {
            return String::new();
        };
        let pairs: Vec<u8> = (1..=m.pairs)
            .filter(|p| {
                pair_unheard(m, *p) && feeds_pair(s.strip.left.iter().chain(&s.strip.right), *p)
            })
            .collect();
        match pairs.first() {
            Some(p) => format!(
                "Nothing hears {} {} yet: calls get only 1 2. Add it to an output, or turn on separate tracks (i, t).",
                p * 2 - 1,
                p * 2
            ),
            None => String::new(),
        }
    }

    /// After a change to what goes where: warn when a mic can reach speakers.
    fn check_feedback(&mut self) {
        if let Some((main, rest)) = self.feedback_warning() {
            self.say(main, rest);
        }
    }

    /// A mic (or line in) that goes into a pair your speakers hear.
    pub fn feedback_warning(&self) -> Option<(String, String)> {
        let m = self.current()?;
        if !m.on {
            return None;
        }
        let g = &self.snap.graph;
        for s in m.sources.iter().filter(|s| s.strip.on && !s.strip.mute) {
            if !is_mic(g, s) {
                continue;
            }
            let chans: Vec<u8> = s.strip.left.iter().chain(&s.strip.right).copied().collect();
            for o in m.listen.iter().filter(|o| o.strip.on && !o.strip.mute) {
                if !o
                    .strip
                    .left
                    .iter()
                    .chain(&o.strip.right)
                    .any(|c| chans.contains(c))
                {
                    continue;
                }
                let kind = g
                    .node_by_name(&o.output)
                    .map(|n| n.output_kind())
                    .unwrap_or(crate::graph::OutputKind::Unknown);
                match kind {
                    crate::graph::OutputKind::Headphones => {}
                    crate::graph::OutputKind::Speakers => {
                        return Some((
                            format!("⚠ {} plays on {}, so it will feed back", s.name, o.name),
                            "use headphones, or take it off that pair".into(),
                        ));
                    }
                    crate::graph::OutputKind::Unknown => {
                        return Some((
                            format!("⚠ {} plays on {}, which may feed back", s.name, o.name),
                            "fine on headphones; on speakers, take it off that pair".into(),
                        ));
                    }
                }
            }
        }
        None
    }

    fn add_pair(&mut self) {
        if self.recording_here() {
            return self.stop_first();
        }
        let Some(m) = self.current_mut() else { return };
        if m.add_pair() {
            let (a, b) = (m.pairs * 2 - 1, m.pairs * 2);
            let name = m.name.clone();
            self.say(
                format!("Added channels {a} {b} to {name}"),
                format!("press {} on a source or output to use them", a % 10),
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
                Some(Row::Side(_, right)) => self.clear_side(right),
                _ => {}
            },
            Focus::Listen => match self.selected_listen_row() {
                Some(Row::Item(i)) => {
                    let l = self.setup.mixes[mix].listen.remove(i);
                    self.open_listen = None;
                    self.say(format!("You no longer hear this mix on {}", l.name), "");
                    self.changed();
                }
                Some(Row::Side(_, right)) => self.clear_side(right),
                _ => {}
            },
            Focus::Channels => {
                if self.recording_here() {
                    return self.stop_first();
                }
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
            Focus::Mixes if self.recording_here() => self.stop_first(),
            Focus::Mixes => self.dialog = Some(Dialog::DeleteMix { yes: false }),
        }
    }

    /// x on an opened left or right row: that side goes to (or hears) nothing.
    fn clear_side(&mut self, right: bool) {
        let is_src = self.selected_item_row().is_some_and(|(_, src)| src);
        let Some((s, name)) = self.strip_mut() else {
            return;
        };
        if right {
            s.right.clear()
        } else {
            s.left.clear()
        }
        let side = if right { "right" } else { "left" };
        let what = if is_src {
            "goes nowhere"
        } else {
            "hears nothing"
        };
        self.say(format!("{name} {side} side {what} now"), "");
        self.changed();
    }

    fn toggle_mix(&mut self) {
        if self.recording_here() {
            return self.stop_first();
        }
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
        if self.recording_here() {
            return self.stop_first();
        }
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
            Focus::Sources | Focus::Listen => {
                let Some((s, name)) = self.strip_mut() else {
                    return;
                };
                s.on = !s.on;
                let t = format!("{name} is {}", if s.on { "on" } else { "off" });
                self.say(t, "");
                self.changed();
                self.check_feedback();
            }
            Focus::Channels => {}
        }
    }

    fn toggle_mute(&mut self) {
        let Some((s, name)) = self.strip_mut() else {
            return;
        };
        s.mute = !s.mute;
        let t = format!("{name} {}", if s.mute { "muted" } else { "unmuted" });
        self.say(t, "");
        self.changed();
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
            Focus::Sources | Focus::Listen => {
                let Some((s, name)) = self.strip_mut() else {
                    return;
                };
                let v = step(&mut s.volume);
                format!("{name} at {v}%")
            }
        };
        self.say(msg, "");
        self.changed();
    }

    fn on_level_row(&self) -> bool {
        matches!(self.selected_item_row(), Some((Row::Level(_), _)))
    }

    fn on_balance_row(&self) -> bool {
        matches!(self.selected_item_row(), Some((Row::Balance(_), _)))
    }

    /// The selected row in Sources or Listen on, and whether it's a source.
    fn selected_item_row(&self) -> Option<(Row, bool)> {
        match self.focus {
            Focus::Sources => self.selected_source_row().map(|r| (r, true)),
            Focus::Listen => self.selected_listen_row().map(|r| (r, false)),
            _ => None,
        }
    }

    /// The volume, mute, balance and channels of the selected source or
    /// output, with its name. Sources and outputs share these, so every key
    /// that changes them goes through here.
    fn strip_mut(&mut self) -> Option<(&mut Strip, String)> {
        let (row, is_src) = self.selected_item_row()?;
        let i = row.item()?;
        let m = self.setup.mixes.get_mut(self.mix)?;
        if is_src {
            let s = m.sources.get_mut(i)?;
            Some((&mut s.strip, s.name.clone()))
        } else {
            let l = m.listen.get_mut(i)?;
            Some((&mut l.strip, l.name.clone()))
        }
    }

    fn balance(&mut self, delta: i16) {
        let Some((s, name)) = self.strip_mut() else {
            return;
        };
        let max = MAX_BALANCE as i16;
        s.balance = (s.balance as i16 + delta).clamp(-max, max) as i8;
        let t = format!("{name}: {}", balance_text(s.balance));
        self.say(t, "");
        self.changed();
    }

    fn center_balance(&mut self) {
        let Some((s, name)) = self.strip_mut() else {
            return;
        };
        s.balance = 0;
        self.say(format!("{name}: {}", balance_text(0)), "");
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

    /// Keys on the keys & settings screen: ↑↓ move between the settings,
    /// ←→ change one, ⏎ types a new record folder, esc closes.
    fn help_key(&mut self, k: KeyEvent, sel: usize, edit: Option<String>) {
        use setup::{Highlight, RecordFormat};
        fn cycle<T: Copy + PartialEq>(all: &[T], now: T, fwd: bool) -> T {
            let i = all.iter().position(|v| *v == now).unwrap_or(0);
            let n = all.len();
            all[if fwd { (i + 1) % n } else { (i + n - 1) % n }]
        }
        if let Some(mut text) = edit {
            match k.code {
                KeyCode::Enter => {
                    let t = text.trim().trim_end_matches('/').to_string();
                    let t = if t == setup::RECORD_FOLDER {
                        String::new()
                    } else {
                        t
                    };
                    if t != self.setup.settings.record_folder {
                        self.setup.settings.record_folder = t;
                        self.changed();
                    }
                    self.dialog = Some(Dialog::Help { sel, edit: None });
                }
                KeyCode::Esc => self.dialog = Some(Dialog::Help { sel, edit: None }),
                KeyCode::Backspace => {
                    text.pop();
                    self.dialog = Some(Dialog::Help {
                        sel,
                        edit: Some(text),
                    });
                }
                KeyCode::Char(ch) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                    if text.chars().count() < 200 {
                        text.push(ch);
                    }
                    self.dialog = Some(Dialog::Help {
                        sel,
                        edit: Some(text),
                    });
                }
                _ => {
                    self.dialog = Some(Dialog::Help {
                        sel,
                        edit: Some(text),
                    })
                }
            }
            return;
        }
        let set = &mut self.setup.settings;
        let mut sel = sel;
        let mut edit = None;
        match k.code {
            KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') => return,
            KeyCode::Up | KeyCode::Char('k') => sel = sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => sel = (sel + 1).min(2),
            KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') => {
                let fwd = matches!(k.code, KeyCode::Right | KeyCode::Char('l'));
                match sel {
                    0 => set.highlight = cycle(&Highlight::ALL, set.highlight, fwd),
                    2 => set.record_format = cycle(&RecordFormat::ALL, set.record_format, fwd),
                    _ => {}
                }
                if sel != 1 {
                    self.changed();
                }
            }
            KeyCode::Enter if sel == 1 => edit = Some(set.folder_text().to_string()),
            _ => {}
        }
        self.dialog = Some(Dialog::Help { sel, edit });
    }

    fn dialog_key(&mut self, k: KeyEvent) {
        let Some(d) = self.dialog.take() else { return };
        let keep = |s: &mut App, d: Dialog| s.dialog = Some(d);
        match d {
            Dialog::Help { sel, edit } => self.help_key(k, sel, edit),
            Dialog::Record { sel, yes } => self.record_box_key(k, sel, yes),
            Dialog::StopRec { yes } => match button(&k, yes) {
                Answer::Yes => self.stop_recording(),
                Answer::No => {}
                Answer::Pick(yes) => keep(self, Dialog::StopRec { yes }),
            },
            Dialog::Close { yes } => match button(&k, yes) {
                Answer::Yes => self.quit = true,
                Answer::No => {}
                Answer::Pick(yes) => keep(self, Dialog::Close { yes }),
            },
            Dialog::Reset { yes } => match button(&k, yes) {
                Answer::Yes => self.reset(),
                Answer::No => self.say("Nothing was reset", ""),
                Answer::Pick(yes) => keep(self, Dialog::Reset { yes }),
            },
            Dialog::DeleteMix { yes } => match button(&k, yes) {
                Answer::Yes => {
                    if self.mix < self.setup.mixes.len() {
                        let m = self.setup.mixes.remove(self.mix);
                        self.select_mix(self.mix.min(self.setup.mixes.len().saturating_sub(1)));
                        self.cur[Focus::Mixes.index()] = self.mix;
                        self.say(format!("Deleted {}", m.name), "");
                        self.changed();
                    }
                }
                Answer::No => {}
                Answer::Pick(yes) => keep(self, Dialog::DeleteMix { yes }),
            },
            Dialog::Pair { pair, sel } => {
                let total = self
                    .current()
                    .map_or(0, |m| m.sources.len() + m.listen.len());
                match k.code {
                    KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => {}
                    KeyCode::Up | KeyCode::Char('k') => keep(
                        self,
                        Dialog::Pair {
                            pair,
                            sel: sel.saturating_sub(1),
                        },
                    ),
                    KeyCode::Down | KeyCode::Char('j') => keep(
                        self,
                        Dialog::Pair {
                            pair,
                            sel: (sel + 1).min(total.saturating_sub(1)),
                        },
                    ),
                    KeyCode::Char(' ') | KeyCode::Char('x') if total > 0 => {
                        self.toggle_in_pair(pair, sel);
                        keep(self, Dialog::Pair { pair, sel });
                    }
                    _ => keep(self, Dialog::Pair { pair, sel }),
                }
            }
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
                        m.add_listen(Listen::new(&p.label, &p.match_name));
                        let name = m.name.clone();
                        self.say(
                            format!("You hear {name} on {} now", p.label),
                            "on channels 1 2",
                        );
                        self.changed();
                        self.check_feedback();
                    }
                }
                _ => keep(self, Dialog::AddOutput { outputs, sel }),
            },
            Dialog::NewMix {
                mut name,
                mut mic,
                mut devices,
                mut row,
            } => {
                match k.code {
                    KeyCode::Esc => return,
                    KeyCode::Up | KeyCode::BackTab => row = row.saturating_sub(1),
                    KeyCode::Down | KeyCode::Tab => row = (row + 1).min(4),
                    KeyCode::Char(' ') if row > 0 => match row {
                        1 => mic = false,
                        2 => mic = true,
                        3 => devices = false,
                        _ => devices = true,
                    },
                    KeyCode::Backspace => {
                        name.pop();
                    }
                    KeyCode::Enter if !name.trim().is_empty() => {
                        return self.new_mix(name.trim(), mic, devices);
                    }
                    KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                        if name.chars().count() < 30 {
                            name.push(c);
                        }
                        row = 0;
                    }
                    _ => {}
                }
                keep(
                    self,
                    Dialog::NewMix {
                        name,
                        mic,
                        devices,
                        row,
                    },
                );
            }
            Dialog::SwitchKind { yes } => match button(&k, yes) {
                Answer::Yes => self.switch_kind(),
                Answer::No => {}
                Answer::Pick(yes) => keep(self, Dialog::SwitchKind { yes }),
            },
            Dialog::Route {
                src,
                item,
                mut sel,
                mut sides,
                before,
            } => {
                let pairs = self.current().map_or(1, |m| m.pairs);
                let lines: Vec<RouteLine> = route_lines(pairs, sides)
                    .into_iter()
                    .filter(|l| l.pickable())
                    .collect();
                sel = sel.min(lines.len().saturating_sub(1));
                let here = lines.get(sel).copied();
                match (k.code, here) {
                    (KeyCode::Esc, _) => {
                        if let Some((st, name)) = self.strip_at(src, item)
                            && (st.left.clone(), st.right.clone()) != before
                        {
                            (st.left, st.right) = before;
                            let verb = if src { "goes to" } else { "hears" };
                            let t = format!("{name} {verb} {} again", st.route_text());
                            self.say(t, "");
                            self.changed();
                        }
                        return;
                    }
                    (KeyCode::Char('q'), _) => return,
                    (KeyCode::Up | KeyCode::Char('k'), _) => sel = sel.saturating_sub(1),
                    (KeyCode::Down | KeyCode::Char('j'), _) => {
                        sel = (sel + 1).min(lines.len().saturating_sub(1))
                    }
                    (KeyCode::Char(' ') | KeyCode::Enter, Some(RouteLine::Switch)) => {
                        sides = !sides;
                        sel = 0;
                    }
                    (KeyCode::Char(' ') | KeyCode::Enter, Some(RouteLine::AddPair)) => {
                        let before = self.current().map_or(0, |m| m.pairs);
                        self.add_pair();
                        if let Some(m) = self.current()
                            && m.pairs > before
                        {
                            let (a, b) = (m.pairs * 2 - 1, m.pairs * 2);
                            let name = m.name.clone();
                            self.say(
                                format!("Added channels {a} {b} to {name}"),
                                "space ticks them",
                            );
                        }
                        // The cursor goes to the new pair, ready to tick.
                        sel = self.current().map_or(0, |m| m.pairs as usize - 1);
                    }
                    (KeyCode::Char(' '), Some(l)) => self.tick_route(src, item, l),
                    (KeyCode::Enter, _) => return,
                    _ => {}
                }
                keep(
                    self,
                    Dialog::Route {
                        src,
                        item,
                        sel,
                        sides,
                        before,
                    },
                );
            }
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

    /// Space on a pair or a channel in the channel list.
    fn tick_route(&mut self, src: bool, item: usize, line: RouteLine) {
        let Some((st, name)) = self.strip_at(src, item) else {
            return;
        };
        match line {
            RouteLine::Pair(p) => st.toggle_pair(p),
            RouteLine::Side(right, ch) => st.toggle_side(right, ch),
            _ => return,
        }
        let verb = if src { "goes to" } else { "hears" };
        let t = format!("{name} {verb} {}", st.route_text());
        let hint = if src {
            self.unheard_hint(item)
        } else {
            String::new()
        };
        self.say(t, hint);
        self.changed();
        self.check_feedback();
    }

    /// Apps using a mix right now: playing into an output, or recording
    /// from a mic. They lose it when the mix is made again.
    pub fn mix_users(&self, m: &Mix) -> Vec<String> {
        let g = &self.snap.graph;
        let Some(node) = g.node_by_name(&m.node_name()) else {
            return vec![];
        };
        let mut v: Vec<String> = vec![];
        for l in g.links.values() {
            let other = if l.in_node == node.id {
                l.out_node
            } else if l.out_node == node.id {
                l.in_node
            } else {
                continue;
            };
            let Some(n) = g.nodes.get(&other) else {
                continue;
            };
            if n.ours || n.tsunagi || !n.class.starts_with("Stream/") {
                continue;
            }
            let name = n.label().to_string();
            if !v.contains(&name) {
                v.push(name);
            }
        }
        v.sort();
        v
    }

    fn switch_kind(&mut self) {
        let Some(m) = self.current_mut() else { return };
        m.kind = match m.kind {
            MixKind::Output => MixKind::Mic,
            MixKind::Mic => MixKind::Output,
        };
        let (name, mic) = (m.name.clone(), m.kind == MixKind::Mic);
        self.say(
            format!("{name} is {} now", if mic { "a mic" } else { "an output" }),
            "apps that used it need to pick it again",
        );
        self.changed();
    }

    /// Space in the pair list: a source goes into the pair or comes out,
    /// an output starts or stops hearing it.
    fn toggle_in_pair(&mut self, pair: u8, sel: usize) {
        let Some(m) = self.current_mut() else { return };
        let (a, b) = (pair * 2 - 1, pair * 2);
        let n = m.sources.len();
        let msg = if sel < n {
            let s = &mut m.sources[sel];
            s.strip.toggle_pair(pair);
            if s.strip.pairs().contains(&pair) {
                format!("{} now goes to {a} {b}", s.name)
            } else {
                format!("{} no longer goes to {a} {b}", s.name)
            }
        } else if let Some(o) = m.listen.get_mut(sel - n) {
            o.strip.toggle_pair(pair);
            if o.strip.pairs().contains(&pair) {
                format!("{} now hears {a} {b}", o.name)
            } else {
                format!("{} no longer hears {a} {b}", o.name)
            }
        } else {
            return;
        };
        self.say(msg, "");
        self.changed();
        self.check_feedback();
    }

    fn add_source(&mut self, p: Pick) {
        let Some(m) = self.current_mut() else { return };
        let mut s = Source::new(&p.label, &p.match_name, p.by);
        if m.kind == MixKind::Mic && p.by == MatchBy::App {
            s.strip.volume = MIC_MIX_APP_VOLUME;
        }
        let vol = s.strip.volume;
        m.add_source(s);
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
        self.check_feedback();
    }

    /// The default mic, or the default speakers or headphones, that
    /// "your devices" would add. None when there isn't one.
    pub fn your_device(&self, mic: bool) -> Option<&Node> {
        let g = &self.snap.graph;
        let name = if mic {
            g.default_source.as_ref()
        } else {
            g.default_sink.as_ref()
        };
        name.and_then(|n| g.node_by_name(n))
            .filter(|n| !n.name.starts_with(setup::NODE_PREFIX))
    }

    /// Makes a mix. An output with your devices is heard on your speakers
    /// or headphones; a mic with your devices has your mic in it.
    pub fn new_mix(&mut self, name: &str, mic: bool, devices: bool) {
        let id = self.setup.new_mix_id(name);
        let kind = if mic { MixKind::Mic } else { MixKind::Output };
        let mut m = Mix::new(name, &id, kind);
        if devices && let Some(n) = self.your_device(mic) {
            if mic {
                m.add_source(Source::new(n.label(), &n.name, MatchBy::Device));
            } else {
                m.add_listen(Listen::new(n.label(), &n.name));
            }
        }
        m.on = true;
        self.setup.mixes.push(m);
        let i = self.setup.mixes.len() - 1;
        self.select_mix(i);
        self.cur[Focus::Mixes.index()] = i;
        self.focus = Focus::Sources;
        let hint = match (mic, devices) {
            (true, true) => "Calls can pick it as their mic. Press a to add music.",
            (true, false) => "Press a to add a source. Calls can pick it as their mic.",
            (false, _) => "Press a to add apps. Apps can also pick it as their output.",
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
        // A change from just before must not write the file back.
        self.save_at = None;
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
    let (setup, new_ids) = setup::load_with_ids(path).map_err(|e| {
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
    if new_ids {
        // A file from before sources had ids: keep the ones just given.
        app.saved = setup::save(path, &app.setup);
    }
    if let Some(s) = first {
        app.snap = s;
    }
    let mut terminal = ratatui::init();
    let result = main_loop(&mut terminal, &mut app, &engine);
    app.save_now();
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
    // Draw only when something on screen may have changed: a key, a resize,
    // news from PipeWire, meters that moved, or a save.
    let mut dirty = true;
    loop {
        if app.apply {
            app.apply = false;
            engine.send(Cmd::Apply(app.setup.clone()));
        }
        if app.fix_defaults {
            app.fix_defaults = false;
            engine.send(Cmd::FixDefaults);
        }
        for c in app.cmds.drain(..) {
            engine.send(c);
        }
        while let Ok(ev) = engine.events.try_recv() {
            match ev {
                Event::Graph(s) => {
                    app.snap = s;
                    dirty = true;
                }
                Event::Levels(l) => dirty |= app.on_levels(l),
                Event::Problem(p) => {
                    app.status = (p, String::new());
                    dirty = true;
                }
                Event::DefaultsFixed(msgs) => {
                    if !msgs.is_empty() {
                        app.status.1 = msgs.join(". ");
                        dirty = true;
                    }
                }
                Event::Recording(r) => {
                    app.on_recording(r);
                    dirty = true;
                }
                Event::Rec(n) => dirty |= app.on_rec_news(n),
                Event::Stopped => return Err(anyhow::anyhow!("PipeWire went away")),
                Event::Ready { .. } => {}
            }
        }
        dirty |= app.save_if_due();
        if app.quit || crate::stop_signal::asked() {
            return Ok(());
        }
        if dirty {
            dirty = false;
            let drawn = terminal.draw(|f| {
                let area = f.area();
                let c = draw::draw(app, area.width, area.height);
                c.render(area, f.buffer_mut());
            });
            if drawn.is_err() {
                // The terminal is gone: quit and clean up.
                return Ok(());
            }
        }
        match keys.recv_timeout(Duration::from_millis(40)) {
            Ok(Some(k)) => {
                app.key(k);
                // Take any keys typed at the same time before drawing again.
                while let Ok(Some(k)) = keys.try_recv() {
                    app.key(k);
                }
                dirty = true;
            }
            Ok(None) => {
                // A resize: ratatui notices the new size on the next draw.
                dirty = true;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}
