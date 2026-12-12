//! Recording, on the screen side: what the record box shows, starting and
//! stopping, and the news that comes back while it runs.

use super::{Answer, App, Dialog, button, feeds_pair};
use crate::engine::Cmd;
use crate::graph::Graph;
use crate::record::{self, FileSpec, News, Plan, Take};
use crate::setup::{MatchBy, Mix, MixKind, Source};
use crossterm::event::{KeyCode, KeyEvent};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Under this much recording time left on the disk, the space line is red.
const LOW_SPACE_SECS: f64 = 2.0 * 3600.0;
/// The rate used to guess how long the free space lasts. The real rate is
/// whatever PipeWire runs at, usually this.
const GUESS_RATE: f64 = 48_000.0;
/// How long "too loud" stays on a pair after it hit the top.
pub const TOO_LOUD_FOR: Duration = Duration::from_secs(10);

/// A recording that's going on.
#[derive(Clone, Debug)]
pub struct RecState {
    pub mix_id: String,
    pub mix_name: String,
    pub folder: PathBuf,
    /// The file names (without the date) of each pair, in order.
    pub names: Vec<String>,
    /// The mixed file's name, when there is one.
    pub mixed: Option<String>,
    pub secs: f64,
    pub bytes: u64,
    /// Pairs that hit full scale, and when.
    pub too_loud: Vec<(u8, Instant)>,
    /// Writing failed: why. The files so far are kept.
    pub failed: Option<String>,
}

impl RecState {
    pub fn files(&self) -> usize {
        self.names.len() + usize::from(self.mixed.is_some())
    }

    /// True while "too loud" should show on this pair.
    pub fn loud(&self, pair: u8) -> bool {
        self.too_loud
            .iter()
            .any(|(p, t)| *p == pair && t.elapsed() < TOO_LOUD_FOR)
    }
}

/// One file in the record box.
#[derive(Clone, Debug, PartialEq)]
pub struct RecRow {
    pub pair: u8,
    /// The sources on the pair, "Music, Sound effects".
    pub what: String,
    /// The file name without the date: "Music.wav".
    pub file: String,
    /// Every source on the pair is a one-channel device.
    pub mono: bool,
    /// Nothing on the pair is playing or plugged in right now.
    pub silent: bool,
}

/// Everything the record box shows, worked out from the setup and what's
/// in PipeWire right now.
#[derive(Clone, Debug, PartialEq)]
pub struct RecView {
    pub stamp: String,
    pub rows: Vec<RecRow>,
    pub mixed_file: String,
    pub folder: PathBuf,
    pub folder_text: String,
    pub format: &'static str,
    /// The space line, and whether it's low.
    pub space: Option<(String, bool)>,
    pub warnings: Vec<String>,
}

/// "A", "A and B", "A, B and C".
fn and_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [a] => a.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Sources that are on and go into a pair.
fn on_pair(m: &Mix, pair: u8) -> Vec<&Source> {
    m.sources
        .iter()
        .filter(|s| s.strip.on && feeds_pair(s.strip.left.iter().chain(&s.strip.right), pair))
        .collect()
}

/// A device with just one channel, like most USB mics.
fn mono_source(g: &Graph, s: &Source) -> bool {
    if s.by != MatchBy::Device {
        return false;
    }
    let nodes = g.matches(s.by, &s.match_name);
    !nodes.is_empty() && nodes.iter().all(|n| g.sound_outputs(n).len() == 1)
}

/// "1.6 GB"; whole numbers from 10 GB up.
fn space_size(bytes: u64) -> String {
    if bytes >= 10_000_000_000 {
        format!("{:.0} GB", bytes as f64 / 1e9)
    } else {
        record::size(bytes)
    }
}

/// The files a recording of `m` would make, and what to warn about.
pub fn view(app: &App, m: &Mix) -> RecView {
    let g = &app.snap.graph;
    let set = &app.setup.settings;
    let stamp = record::stamp();
    let mut rows: Vec<RecRow> = vec![];
    let mut warnings = vec![];
    let mut silent_warn = vec![];
    // One file per pair that has something going into it (1 2 when none do).
    let mut pairs: Vec<u8> = (1..=m.pairs)
        .filter(|p| !on_pair(m, *p).is_empty())
        .collect();
    if pairs.is_empty() {
        pairs.push(1);
    }
    for p in pairs {
        let on = on_pair(m, p);
        let (a, b) = (p * 2 - 1, p * 2);
        let names: Vec<&str> = on.iter().map(|s| s.name.as_str()).collect();
        let present: Vec<&&Source> = on
            .iter()
            .filter(|s| !g.matches(s.by, &s.match_name).is_empty())
            .collect();
        let silent = present.is_empty();
        let label = match names.first() {
            Some(n) => record::file_safe(n),
            None => record::file_safe(&format!("{} {a} {b}", m.name)),
        };
        if names.len() > 1 {
            warnings.push(format!(
                "{} share {a} {b}, so they end up in one file.",
                and_list(&names)
            ));
        }
        if silent && !on.is_empty() {
            let devices = on.iter().all(|s| s.by == MatchBy::Device);
            let verb = match (on.len() > 1, devices) {
                (false, false) => "isn't playing",
                (true, false) => "aren't playing",
                (false, true) => "isn't plugged in",
                (true, true) => "aren't plugged in",
            };
            silent_warn.push(format!(
                "{} {verb}, so the {a} {b} file is silent for now.",
                and_list(&names)
            ));
        }
        rows.push(RecRow {
            pair: p,
            what: if names.is_empty() {
                "nothing yet".into()
            } else {
                names.join(", ")
            },
            file: label,
            mono: !on.is_empty() && on.iter().all(|s| mono_source(g, s)),
            silent,
        });
    }
    // Two pairs with the same first source get their channels added.
    let labels: Vec<String> = rows.iter().map(|r| r.file.clone()).collect();
    for r in rows.iter_mut() {
        if labels.iter().filter(|l| **l == r.file).count() > 1 {
            r.file = format!("{} {} {}", r.file, r.pair * 2 - 1, r.pair * 2);
        }
    }
    let mut mixed = record::file_safe(&m.name);
    if rows.iter().any(|r| r.file == mixed) {
        mixed += " (mixed)";
    }
    for r in rows.iter_mut() {
        r.file += ".wav";
    }
    let mixed_file = format!("{mixed}.wav");
    warnings.extend(silent_warn);
    // Sources nobody in Listen on hears (an output mix only: a mic mix is
    // for calls, and you don't want to hear yourself).
    if m.kind == MixKind::Output {
        let unheard: Vec<&str> = m
            .sources
            .iter()
            .filter(|s| s.strip.on)
            .filter(|s| {
                let chans: Vec<u8> = s.strip.left.iter().chain(&s.strip.right).copied().collect();
                !chans.is_empty()
                    && !m.listen.iter().any(|o| {
                        o.strip.on
                            && o.strip
                                .left
                                .iter()
                                .chain(&o.strip.right)
                                .any(|c| chans.contains(c))
                    })
            })
            .map(|s| s.name.as_str())
            .collect();
        let all = m.sources.iter().filter(|s| s.strip.on).count();
        if !unheard.is_empty() && unheard.len() == all && all > 1 {
            warnings
                .push("Nothing in Listen on hears this mix, so you won't hear any of it.".into());
        } else if unheard.len() > 2 {
            warnings.push(format!(
                "Nothing in Listen on hears {} and {} more, so you won't hear them.",
                unheard[0],
                unheard.len() - 1
            ));
        } else if !unheard.is_empty() {
            let them = if unheard.len() == 1 { "it" } else { "them" };
            warnings.push(format!(
                "Nothing in Listen on hears {}, so you won't hear {them}.",
                and_list(&unheard)
            ));
        }
    }
    let folder = set.folder_path();
    let folder_text = set.folder_text().to_string();
    if !folder.is_dir() {
        warnings.push("The folder isn't there yet. It's made when you start.".to_string());
    }
    // How long the free space lasts at this format.
    let chans: usize = rows
        .iter()
        .map(|r| if r.mono && app.rec_mono { 1 } else { 2 })
        .sum::<usize>()
        + if app.rec_mixed { 2 } else { 0 };
    let per_sec = GUESS_RATE * set.record_format.bytes() as f64 * chans as f64;
    let space = record::free_space(&folder).map(|free| {
        let secs = free as f64 / per_sec.max(1.0);
        let low = secs < LOW_SPACE_SECS;
        let t = if low {
            format!("Only {} free, {}", space_size(free), record::about(secs))
        } else {
            format!("{} free, {}", space_size(free), record::about(secs))
        };
        (t, low)
    });
    RecView {
        stamp,
        rows,
        mixed_file,
        folder,
        folder_text,
        format: set.record_format.name(),
        space,
        warnings,
    }
}

/// "42 minutes so far".
fn so_far(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s < 60 {
        format!("{s} seconds so far")
    } else if s < 3600 {
        let m = s / 60;
        format!("{m} {} so far", if m == 1 { "minute" } else { "minutes" })
    } else {
        format!("{} so far", record::long_time(secs))
    }
}

impl App {
    /// The current mix is the one being recorded.
    pub fn recording_here(&self) -> bool {
        match (&self.rec, self.current()) {
            (Some(r), Some(m)) => r.mix_id == m.id,
            _ => false,
        }
    }

    pub(super) fn stop_first(&mut self) {
        self.say(
            "Stop recording first",
            "this would remake the mix and cut the recording (r stops it)",
        );
    }

    /// r: the record box, or the stop dialog while recording.
    /// `r`: starts right away with the last choices (⏎ on the Record row
    /// shows them first), or asks before stopping.
    pub(super) fn record_key(&mut self) {
        if self.rec.is_some() {
            self.dialog = Some(Dialog::StopRec { yes: false });
            return;
        }
        let Some(m) = self.current() else {
            self.say("Make a mix first", "press n");
            return;
        };
        if !m.on {
            let name = m.name.clone();
            self.say(format!("{name} is off"), "turn it on to record it (space)");
            return;
        }
        self.start_recording();
    }

    /// ⏎ on the Record row.
    pub(super) fn open_record(&mut self) {
        if self.rec.is_some() {
            self.dialog = Some(Dialog::StopRec { yes: false });
            return;
        }
        let Some(m) = self.current() else {
            self.say("Make a mix first", "press n");
            return;
        };
        if !m.on {
            let name = m.name.clone();
            self.say(format!("{name} is off"), "turn it on to record it (space)");
            return;
        }
        self.dialog = Some(Dialog::Record { sel: 2, yes: true });
    }

    pub(super) fn record_box_key(&mut self, k: KeyEvent, sel: usize, yes: bool) {
        let keep =
            |s: &mut App, sel: usize, yes: bool| s.dialog = Some(Dialog::Record { sel, yes });
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => {}
            KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => {
                keep(self, sel.saturating_sub(1), yes)
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => keep(self, (sel + 1).min(2), yes),
            KeyCode::Char(' ') if sel < 2 => {
                if sel == 0 {
                    self.rec_mono = !self.rec_mono;
                } else {
                    self.rec_mixed = !self.rec_mixed;
                }
                keep(self, sel, yes)
            }
            KeyCode::Enter if sel == 2 && !yes => {}
            KeyCode::Enter | KeyCode::Char('y') => self.start_recording(),
            _ if sel == 2 => match button(&k, yes) {
                Answer::Pick(yes) => keep(self, sel, yes),
                Answer::Yes => self.start_recording(),
                Answer::No => {}
            },
            _ => keep(self, sel, yes),
        }
    }

    fn start_recording(&mut self) {
        let Some(m) = self.current() else { return };
        if !m.on {
            return;
        }
        let v = view(self, m);
        let (mix_id, name, channels) = (m.id.clone(), m.name.clone(), m.channels() as usize);
        let mut files: Vec<FileSpec> = v
            .rows
            .iter()
            .map(|r| FileSpec {
                path: v.folder.join(format!("{} {}", v.stamp, r.file)),
                take: Take::Pair {
                    pair: r.pair,
                    mono: r.mono && self.rec_mono,
                },
            })
            .collect();
        if self.rec_mixed {
            files.push(FileSpec {
                path: v.folder.join(format!("{} {}", v.stamp, v.mixed_file)),
                take: Take::Mixed,
            });
        }
        let plan = Plan {
            folder: v.folder.clone(),
            files,
            format: self.setup.settings.record_format,
            channels,
        };
        self.rec = Some(RecState {
            mix_id: mix_id.clone(),
            mix_name: name.clone(),
            folder: v.folder.clone(),
            names: v.rows.iter().map(|r| r.file.clone()).collect(),
            mixed: self.rec_mixed.then(|| v.mixed_file.clone()),
            secs: 0.0,
            bytes: 0,
            too_loud: vec![],
            failed: None,
        });
        self.cmds.push(Cmd::Record { mix_id, plan });
        self.say(format!("Starting to record {name}…"), "");
    }

    pub(super) fn stop_recording(&mut self) {
        if self.rec.is_some() {
            self.cmds.push(Cmd::StopRecord);
            self.say("Stopping…", "finishing the files");
        }
    }

    /// The engine's answer to starting.
    pub fn on_recording(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => {
                if let Some(s) = &self.rec {
                    let t = format!(
                        "Recording {}: {} in {}",
                        s.mix_name,
                        crate::ui::draw::plural_files(s.files()),
                        crate::setup::tilde(&s.folder)
                    );
                    self.say(t, "r stops");
                }
            }
            Err(e) => {
                self.rec = None;
                self.say(
                    format!("⚠ Couldn't start recording: {e}"),
                    "nothing was recorded",
                );
            }
        }
    }

    /// News from the recording. Returns true when the screen changes.
    pub fn on_rec_news(&mut self, n: News) -> bool {
        let Some(s) = self.rec.as_mut() else {
            return false;
        };
        match n {
            News::Progress { secs, bytes } => {
                let tick = secs as u64 != s.secs as u64;
                s.secs = secs;
                s.bytes = bytes;
                // Redraw once a second, and when "too loud" should go.
                tick || s.too_loud.iter().any(|(_, t)| t.elapsed() >= TOO_LOUD_FOR)
            }
            News::TooLoud { pair, secs } => {
                s.too_loud
                    .retain(|(p, t)| *p != pair && t.elapsed() < TOO_LOUD_FOR);
                s.too_loud.push((pair, Instant::now()));
                let mix_id = s.mix_id.clone();
                let who = self
                    .setup
                    .mixes
                    .iter()
                    .find(|m| m.id == mix_id)
                    .map(|m| match on_pair(m, pair).first() {
                        Some(src) => src.name.clone(),
                        None => m.name.clone(),
                    })
                    .unwrap_or_default();
                self.say(
                    format!(
                        "⚠ {who} on {} {} hit the top at {}. Turn it down a little.",
                        pair * 2 - 1,
                        pair * 2,
                        record::clock(secs)
                    ),
                    "the recording keeps going",
                );
                true
            }
            News::Failed(e) => {
                s.failed = Some(e);
                // The writer stops; let the engine drop the stream too.
                self.cmds.push(Cmd::StopRecord);
                true
            }
            News::Done {
                files,
                secs,
                bytes,
                dropped,
            } => {
                let Some(s) = self.rec.take() else {
                    return false;
                };
                // In case the writer stopped by itself.
                self.cmds.push(Cmd::StopRecord);
                let place = crate::setup::tilde(&s.folder);
                let what = format!("{}, {}", record::long_time(secs), record::size(bytes));
                let lost = if dropped > 0 {
                    ". A moment or two is missing: the disk was too slow."
                } else {
                    ""
                };
                match s.failed {
                    Some(e) => self.say(
                        format!("⚠ Recording stopped: {e}"),
                        format!(
                            "kept {} in {place}, {what}",
                            crate::ui::draw::plural_files(files.len())
                        ),
                    ),
                    None if files.is_empty() => {
                        self.say("Stopped before any sound came", "no files were made")
                    }
                    None => self.say(
                        format!(
                            "Saved {} in {place}",
                            crate::ui::draw::plural_files(files.len())
                        ),
                        format!("{what}{lost}"),
                    ),
                }
                true
            }
        }
    }

    /// The lines of the stop dialog.
    pub fn stop_lines(&self, width: usize) -> Vec<String> {
        let Some(s) = &self.rec else { return vec![] };
        let mut v = vec![
            format!("{}, in {}:", so_far(s.secs), crate::setup::tilde(&s.folder)),
            String::new(),
        ];
        // The file names, wrapped to the box.
        let mut line = String::new();
        for (i, n) in s.names.iter().enumerate() {
            let piece = if i + 1 < s.names.len() {
                format!("{n},")
            } else {
                n.clone()
            };
            if !line.is_empty() && line.chars().count() + 1 + piece.chars().count() > width {
                v.push(format!("  {line}"));
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line += &piece;
        }
        v.push(format!("  {line}"));
        let total = record::size(s.bytes);
        match &s.mixed {
            Some(m) => v.push(format!("  and {m} (everything mixed), {total} in all.")),
            None => v.push(format!("  {total} in all.")),
        }
        v
    }
}
