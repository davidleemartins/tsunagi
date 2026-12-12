//! The setup file: `~/.config/tsunagi/setup.toml`.
//!
//! This is the only file Tsunagi writes. It holds the mixes, their sources,
//! channel pairs, volumes and where each mix is heard. The app saves it as
//! you go, always by writing a temporary file and renaming it over the old one.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Channels go up to 10, so a mix has at most 5 pairs (keys 1-9 and 0).
pub const MAX_PAIRS: u8 = 5;
pub const MAX_VOLUME: u8 = 150;
pub const MAX_BALANCE: i8 = 100;
pub const NODE_PREFIX: &str = "tsunagi.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    #[serde(default = "one")]
    pub version: u32,
    /// The choices on the keys & settings screen. Saved only when one of
    /// them isn't the default.
    #[serde(default, skip_serializing_if = "Settings::is_default")]
    pub settings: Settings,
    #[serde(default, rename = "mix")]
    pub mixes: Vec<Mix>,
}

/// How the item the cursor is on stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Highlight {
    /// A yellow line round it.
    Outline,
    /// A yellow mark at each end.
    Marks,
    /// The line where there's room for it, the marks where lines touch.
    #[default]
    Both,
    /// Only the plain highlight.
    None,
}

impl Highlight {
    pub const ALL: [Highlight; 4] = [
        Highlight::Outline,
        Highlight::Marks,
        Highlight::Both,
        Highlight::None,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Highlight::Outline => "Outline",
            Highlight::Marks => "Marks",
            Highlight::Both => "Both",
            Highlight::None => "None",
        }
    }
    pub fn note(self) -> &'static str {
        match self {
            Highlight::Outline => "a line round what you're on",
            Highlight::Marks => "a yellow mark at each end",
            Highlight::Both => "outline, marks at the joins",
            Highlight::None => "the plain highlight only",
        }
    }
}

/// What recordings are saved as. All of them are WAV files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RecordFormat {
    #[serde(rename = "16-bit")]
    Int16,
    #[default]
    #[serde(rename = "24-bit")]
    Int24,
    #[serde(rename = "32-bit float")]
    Float32,
}

impl RecordFormat {
    pub const ALL: [RecordFormat; 3] = [
        RecordFormat::Int16,
        RecordFormat::Int24,
        RecordFormat::Float32,
    ];
    pub fn name(self) -> &'static str {
        match self {
            RecordFormat::Int16 => "16-bit",
            RecordFormat::Int24 => "24-bit",
            RecordFormat::Float32 => "32-bit float",
        }
    }
    /// Bytes per sample in the file.
    pub fn bytes(self) -> usize {
        match self {
            RecordFormat::Int16 => 2,
            RecordFormat::Int24 => 3,
            RecordFormat::Float32 => 4,
        }
    }
}

/// The record folder when none is set.
pub const RECORD_FOLDER: &str = "~/Music/Tsunagi";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Settings {
    #[serde(default, skip_serializing_if = "is_default")]
    pub highlight: Highlight,
    /// Where recordings go. `~` stands for the home folder.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub record_folder: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub record_format: RecordFormat,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

impl Settings {
    fn is_default(&self) -> bool {
        *self == Settings::default()
    }

    /// The record folder as written (with `~`), for the screen.
    pub fn folder_text(&self) -> &str {
        if self.record_folder.is_empty() {
            RECORD_FOLDER
        } else {
            &self.record_folder
        }
    }

    /// The record folder as a real path, with `~` turned into the home folder.
    pub fn folder_path(&self) -> PathBuf {
        expand_home(self.folder_text())
    }
}

/// `~` or `~/x` to the home folder.
pub fn expand_home(p: &str) -> PathBuf {
    if (p == "~" || p.starts_with("~/"))
        && let Some(h) = std::env::var_os("HOME")
    {
        return PathBuf::from(h).join(p.trim_start_matches('~').trim_start_matches('/'));
    }
    PathBuf::from(p)
}

/// A path for the screen, with the home folder written as `~`.
pub fn tilde(p: &Path) -> String {
    if let Some(h) = std::env::var_os("HOME") {
        let h = PathBuf::from(h);
        if let Ok(rest) = p.strip_prefix(&h) {
            if rest.as_os_str().is_empty() {
                return "~".into();
            }
            return format!("~/{}", rest.display());
        }
    }
    p.display().to_string()
}

fn one() -> u32 {
    1
}
fn hundred() -> u8 {
    100
}
fn yes() -> bool {
    true
}
fn one_pair() -> u8 {
    1
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(n: &i8) -> bool {
    *n == 0
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            version: 1,
            settings: Settings::default(),
            mixes: vec![],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MixKind {
    /// Apps see it as a speaker they can play into (an `Audio/Sink`).
    #[default]
    Output,
    /// Apps see it as a microphone they can record from (an `Audio/Source/Virtual`).
    Mic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mix {
    pub name: String,
    /// The part after `tsunagi.` in PipeWire's node name. Made from the name once
    /// and kept, so WirePlumber and other apps keep seeing the same node.
    pub id: String,
    #[serde(default)]
    pub kind: MixKind,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default = "one_pair")]
    pub pairs: u8,
    #[serde(default = "hundred")]
    pub volume: u8,
    /// Give each pair its own track in apps that record 4, 6 or 8
    /// channels. Calls and other stereo apps then hear all pairs mixed.
    #[serde(default, skip_serializing_if = "is_false")]
    pub separate_tracks: bool,
    #[serde(default, rename = "source")]
    pub sources: Vec<Source>,
    #[serde(default, rename = "listen")]
    pub listen: Vec<Listen>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MatchBy {
    /// Match streams by `application.name` (or `node.name`).
    #[default]
    App,
    /// Match a device or another mix by its `node.name`.
    Device,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// What the screen shows.
    pub name: String,
    /// Stays the same while the source is in the mix, so taking another
    /// source off doesn't move this one to another loopback. 0 means not
    /// given yet (an older file); loading gives it one.
    #[serde(default)]
    pub id: u32,
    /// The name it's matched on: an app's `application.name` or a node's `node.name`.
    #[serde(rename = "match")]
    pub match_name: String,
    #[serde(default)]
    pub by: MatchBy,
    #[serde(flatten)]
    pub strip: Strip,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listen {
    pub name: String,
    /// Stays the same while the output is in the list, like a source's id.
    #[serde(default)]
    pub id: u32,
    /// The output's `node.name`.
    pub output: String,
    #[serde(flatten)]
    pub strip: Strip,
}

/// What sources and outputs share: on or off, volume, mute, balance, and
/// which mix channels each side uses. In the setup file these sit right in
/// the source's or output's own table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Strip {
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default = "hundred")]
    pub volume: u8,
    #[serde(default)]
    pub mute: bool,
    /// Mix channels (1-based). For a source: where its left side goes. For
    /// an output: what its left side hears.
    #[serde(default)]
    pub left: Vec<u8>,
    /// Mix channels (1-based) for the right side, the same way.
    #[serde(default)]
    pub right: Vec<u8>,
    /// Left and right balance, -100 (left only) to 100 (right only).
    /// Saved only when it isn't in the middle.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub balance: i8,
}

impl Default for Strip {
    /// On, at 100%, with its left side on 1 and its right side on 2.
    fn default() -> Self {
        Strip {
            on: true,
            volume: 100,
            mute: false,
            left: vec![1],
            right: vec![2],
            balance: 0,
        }
    }
}

/// Anything with a left and right list of channels: a [`Strip`].
pub trait Sides {
    fn sides(&self) -> (&Vec<u8>, &Vec<u8>);
    fn sides_mut(&mut self) -> (&mut Vec<u8>, &mut Vec<u8>);

    /// Pairs (1-based: pair 1 is channels 1 2) this goes to as a whole.
    fn pairs(&self) -> Vec<u8> {
        let (l, r) = self.sides();
        let mut out: Vec<u8> = l
            .iter()
            .filter(|c| *c % 2 == 1 && r.contains(&(*c + 1)))
            .map(|c| c.div_ceil(2))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// True when every channel is part of a whole pair, so the short
    /// `→ 1 2 · 3 4` form says everything.
    fn is_whole_pairs(&self) -> bool {
        let (l, r) = self.sides();
        let pairs = self.pairs();
        l.iter()
            .all(|c| c % 2 == 1 && pairs.contains(&c.div_ceil(2)))
            && r.iter().all(|c| c % 2 == 0 && pairs.contains(&(c / 2)))
    }

    /// Turn a pair on or off, the way a number key does on a whole app.
    fn toggle_pair(&mut self, pair: u8) {
        let (a, b) = (pair * 2 - 1, pair * 2);
        let on = self.pairs().contains(&pair);
        let (l, r) = self.sides_mut();
        if on {
            l.retain(|c| *c != a);
            r.retain(|c| *c != b);
        } else {
            if !l.contains(&a) {
                l.push(a);
            }
            if !r.contains(&b) {
                r.push(b);
            }
            l.sort();
            r.sort();
        }
    }

    /// Turn one channel on or off for one side, the way a number key does on
    /// an opened app's left or right row.
    fn toggle_side(&mut self, right: bool, channel: u8) {
        let (l, r) = self.sides_mut();
        let side = if right { r } else { l };
        if let Some(i) = side.iter().position(|c| *c == channel) {
            side.remove(i);
        } else {
            side.push(channel);
            side.sort();
        }
    }

    /// Take everything off.
    fn clear_sides(&mut self) {
        let (l, r) = self.sides_mut();
        l.clear();
        r.clear();
    }

    /// Drop channels above `channels` (after a pair is removed from the mix).
    fn trim(&mut self, channels: u8) {
        let (l, r) = self.sides_mut();
        l.retain(|c| *c <= channels);
        r.retain(|c| *c <= channels);
    }

    /// Short text for the main screen, like `1 2 · 3 4`, or `L 1 · R 2 4`
    /// when the sides don't line up into pairs.
    fn route_text(&self) -> String {
        if self.is_whole_pairs() {
            let p = self.pairs();
            if p.is_empty() {
                return "nothing".into();
            }
            return p
                .iter()
                .map(|p| format!("{} {}", p * 2 - 1, p * 2))
                .collect::<Vec<_>>()
                .join(" · ");
        }
        let (l, r) = self.sides();
        let f = |v: &Vec<u8>| {
            if v.is_empty() {
                "-".to_string()
            } else {
                v.iter()
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        };
        format!("L {} · R {}", f(l), f(r))
    }
}

impl Sides for Strip {
    fn sides(&self) -> (&Vec<u8>, &Vec<u8>) {
        (&self.left, &self.right)
    }
    fn sides_mut(&mut self) -> (&mut Vec<u8>, &mut Vec<u8>) {
        (&mut self.left, &mut self.right)
    }
}

impl Source {
    pub fn new(name: &str, match_name: &str, by: MatchBy) -> Source {
        Source {
            name: name.to_string(),
            id: 0,
            match_name: match_name.to_string(),
            by,
            strip: Strip::default(),
        }
    }
}

impl Listen {
    pub fn new(name: &str, output: &str) -> Listen {
        Listen {
            name: name.to_string(),
            id: 0,
            output: output.to_string(),
            strip: Strip::default(),
        }
    }
}

impl Mix {
    pub fn new(name: &str, id: &str, kind: MixKind) -> Mix {
        Mix {
            name: name.to_string(),
            id: id.to_string(),
            kind,
            on: true,
            pairs: 1,
            volume: 100,
            separate_tracks: false,
            sources: vec![],
            listen: vec![],
        }
    }

    pub fn node_name(&self) -> String {
        format!("{NODE_PREFIX}{}", self.id)
    }

    pub fn channels(&self) -> u8 {
        self.pairs * 2
    }

    /// Adds a source with an id no other source in this mix has.
    pub fn add_source(&mut self, mut s: Source) -> &mut Source {
        s.id = next_id(self.sources.iter().map(|s| s.id));
        self.sources.push(s);
        self.sources.last_mut().expect("just pushed")
    }

    /// Adds an output to Listen on, with an id no other one has.
    pub fn add_listen(&mut self, mut l: Listen) -> &mut Listen {
        l.id = next_id(self.listen.iter().map(|l| l.id));
        self.listen.push(l);
        self.listen.last_mut().expect("just pushed")
    }

    /// Gives every source and output an id, where the file had none or two
    /// had the same one. Ones that are fine keep theirs.
    /// Returns true when it gave any out.
    pub fn fill_ids(&mut self) -> bool {
        fn fill(ids: Vec<&mut u32>) -> bool {
            let mut gave = false;
            let mut seen = std::collections::HashSet::new();
            let mut used: std::collections::HashSet<u32> = ids.iter().map(|i| **i).collect();
            let mut next = 0;
            for id in ids {
                if *id != 0 && seen.insert(*id) {
                    continue;
                }
                loop {
                    next += 1;
                    if !used.contains(&next) {
                        break;
                    }
                }
                used.insert(next);
                *id = next;
                gave = true;
            }
            gave
        }
        let a = fill(self.sources.iter_mut().map(|s| &mut s.id).collect());
        let b = fill(self.listen.iter_mut().map(|l| &mut l.id).collect());
        a || b
    }

    /// Add a channel pair. Returns false when the mix already has the most.
    pub fn add_pair(&mut self) -> bool {
        if self.pairs >= MAX_PAIRS {
            return false;
        }
        self.pairs += 1;
        true
    }

    /// Remove the last channel pair and anything wired to it. Returns false
    /// when only one pair is left.
    pub fn remove_pair(&mut self) -> bool {
        if self.pairs <= 1 {
            return false;
        }
        self.pairs -= 1;
        let ch = self.channels();
        for s in &mut self.sources {
            s.strip.trim(ch);
        }
        for l in &mut self.listen {
            l.strip.trim(ch);
        }
        true
    }
}

impl Setup {
    /// A node-name-safe id for a new mix, made from its name and unique in this setup.
    pub fn new_mix_id(&self, name: &str) -> String {
        let base = slug(name);
        let base = if base.is_empty() {
            "mix".to_string()
        } else {
            base
        };
        let mut id = base.clone();
        let mut n = 2;
        while self.mixes.iter().any(|m| m.id == id) {
            id = format!("{base}_{n}");
            n += 1;
        }
        id
    }

    /// Checks a loaded setup for things the app can't work with.
    pub fn check(&self) -> Result<(), String> {
        let mut ids = std::collections::HashSet::new();
        for m in &self.mixes {
            if m.id.is_empty() || m.id != slug(&m.id) {
                return Err(format!(
                    "mix \"{}\" has id \"{}\", which should be lowercase letters, digits and _",
                    m.name, m.id
                ));
            }
            if !ids.insert(m.id.clone()) {
                return Err(format!("two mixes use the id \"{}\"", m.id));
            }
            let bal = m
                .sources
                .iter()
                .map(|s| (&s.name, s.strip.balance))
                .chain(m.listen.iter().map(|l| (&l.name, l.strip.balance)));
            for (name, b) in bal {
                if !(-MAX_BALANCE..=MAX_BALANCE).contains(&b) {
                    return Err(format!(
                        "\"{name}\" in mix \"{}\" has balance {b}; it can be -{MAX_BALANCE} to {MAX_BALANCE}",
                        m.name
                    ));
                }
            }
            if m.pairs == 0 || m.pairs > MAX_PAIRS {
                return Err(format!(
                    "mix \"{}\" has {} pairs; it can have 1 to {MAX_PAIRS}",
                    m.name, m.pairs
                ));
            }
        }
        Ok(())
    }
}

/// One more than the biggest id in use (ids start at 1).
fn next_id(ids: impl Iterator<Item = u32>) -> u32 {
    ids.max().unwrap_or(0) + 1
}

/// Lowercase letters and digits, everything else turned into `_`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_string()
}

/// Volume as shown on screen (0-150 %) to the linear factor PipeWire uses.
/// The scale is cubic, the same as wpctl and most volume sliders, so 50 % is
/// about -18 dB.
pub fn volume_to_linear(percent: u8) -> f32 {
    let v = percent as f32 / 100.0;
    v * v * v
}

/// Balance (-100..100) to left and right gains: the far side gets quieter,
/// the near side stays as it is.
pub fn balance_gains(balance: i8) -> (f32, f32) {
    let b = balance.clamp(-MAX_BALANCE, MAX_BALANCE) as f32 / MAX_BALANCE as f32;
    ((1.0 - b.max(0.0)), (1.0 + b.min(0.0)))
}

/// Where the setup file lives: `$TSUNAGI_CONFIG`, or
/// `$XDG_CONFIG_HOME/tsunagi/setup.toml`, or `~/.config/tsunagi/setup.toml`.
pub fn default_path() -> PathBuf {
    if let Some(p) = std::env::var_os("TSUNAGI_CONFIG") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("tsunagi").join("setup.toml")
}

/// Reads the setup. A missing file is an empty setup.
pub fn load(path: &Path) -> Result<Setup, String> {
    load_with_ids(path).map(|(s, _)| s)
}

/// Reads the setup, and says whether any source or output had to be given
/// an id (a file from before ids). The screen saves the file then, so the
/// ids stay the same from now on.
pub fn load_with_ids(path: &Path) -> Result<(Setup, bool), String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Setup::default(), false)),
        Err(e) => return Err(format!("couldn't read {}: {e}", path.display())),
    };
    let mut setup: Setup =
        toml::from_str(&text).map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
    let mut gave = false;
    for m in &mut setup.mixes {
        gave |= m.fill_ids();
    }
    setup
        .check()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((setup, gave))
}

const HEADER: &str = "# Tsunagi patchbay setup. The app saves this as you go.\n\
# Volumes are 0-150 (%). left and right are the mix channels each side goes to.\n\n";

pub fn to_text(setup: &Setup) -> String {
    let body = toml::to_string_pretty(setup).unwrap_or_default();
    format!("{HEADER}{body}")
}

/// Saves the setup atomically: a temporary file next to it, flushed to disk,
/// then renamed over the old one.
pub fn save(path: &Path, setup: &Setup) -> Result<(), String> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let tmp = dir.join(format!(".setup.toml.{}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(to_text(setup).as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| format!("couldn't save {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Setup {
        let mut s = Setup::default();
        let mut m = Mix::new("Stream Mix", "stream_mix", MixKind::Output);
        m.pairs = 2;
        m.add_source(Source::new("Firefox", "Firefox", MatchBy::App));
        let mut mic = Source::new("Fake Mic", "fake_mic", MatchBy::Device);
        mic.strip.left = vec![3];
        mic.strip.right = vec![4];
        mic.strip.volume = 85;
        m.add_source(mic);
        let mut l = Listen::new("Headphones", "fake_headphones");
        l.strip.left = vec![1, 3];
        l.strip.right = vec![2, 4];
        m.add_listen(l);
        s.mixes.push(m);
        let mut off = Mix::new("Zoom Out", "zoom_out", MixKind::Mic);
        off.on = false;
        s.mixes.push(off);
        s
    }

    #[test]
    fn settings_saved_only_when_changed() {
        let mut s = sample();
        assert!(!to_text(&s).contains("[settings]"));
        s.settings.highlight = Highlight::Marks;
        s.settings.record_format = RecordFormat::Float32;
        s.settings.record_folder = "~/Podcasts".into();
        let text = to_text(&s);
        assert!(text.contains("highlight = \"marks\""), "{text}");
        assert!(text.contains("record_format = \"32-bit float\""), "{text}");
        let back: Setup = toml::from_str(&text).unwrap();
        assert_eq!(back, s);
        assert_eq!(Settings::default().folder_text(), "~/Music/Tsunagi");
        let home = std::env::var("HOME").unwrap();
        assert_eq!(
            expand_home("~/Music/Tsunagi"),
            PathBuf::from(&home).join("Music/Tsunagi")
        );
        assert_eq!(tilde(&PathBuf::from(&home).join("a b")), "~/a b");
    }

    #[test]
    fn round_trip() {
        let s = sample();
        let text = to_text(&s);
        let back: Setup = toml::from_str(&text).unwrap();
        assert_eq!(s, back);
        assert!(text.contains("[[mix.source]]"));
        assert!(text.contains("kind = \"mic\""));
    }

    #[test]
    fn missing_fields_get_defaults() {
        let s: Setup = toml::from_str(
            "[[mix]]\nname = \"A\"\nid = \"a\"\n[[mix.source]]\nname = \"F\"\nmatch = \"Firefox\"\n",
        )
        .unwrap();
        let m = &s.mixes[0];
        assert!(m.on);
        assert_eq!(m.pairs, 1);
        assert_eq!(m.kind, MixKind::Output);
        assert_eq!(m.sources[0].strip.volume, 100);
        assert_eq!(m.sources[0].by, MatchBy::App);
        assert!(m.sources[0].strip.left.is_empty());
        assert!(!m.separate_tracks);
        assert_eq!(m.sources[0].strip.balance, 0);
    }

    #[test]
    fn separate_tracks_saved_only_when_on() {
        let mut s = sample();
        assert!(!to_text(&s).contains("separate_tracks"));
        s.mixes[0].separate_tracks = true;
        let text = to_text(&s);
        assert!(text.contains("separate_tracks = true"));
        let back: Setup = toml::from_str(&text).unwrap();
        assert!(back.mixes[0].separate_tracks);
    }

    #[test]
    fn balance_saved_only_when_moved() {
        let mut s = sample();
        assert!(!to_text(&s).contains("balance"));
        s.mixes[0].sources[0].strip.balance = -30;
        s.mixes[0].listen[0].strip.balance = 100;
        let text = to_text(&s);
        assert!(text.contains("balance = -30"), "{text}");
        let back: Setup = toml::from_str(&text).unwrap();
        assert_eq!(back, s);
        assert!(back.check().is_ok());
        s.mixes[0].sources[0].strip.balance = 101;
        assert!(s.check().is_err());
    }

    #[test]
    fn balance_turns_one_side_down() {
        assert_eq!(balance_gains(0), (1.0, 1.0));
        assert_eq!(balance_gains(50), (0.5, 1.0));
        assert_eq!(balance_gains(-100), (1.0, 0.0));
        assert_eq!(balance_gains(-128), (1.0, 0.0));
    }

    #[test]
    fn save_and_load_atomically() {
        let dir = std::env::temp_dir().join(format!("tsunagi-test-{}", std::process::id()));
        let path = dir.join("tsunagi").join("setup.toml");
        let s = sample();
        save(&path, &s).unwrap();
        assert_eq!(load(&path).unwrap(), s);
        // no temporary files left behind
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_files_get_ids_once() {
        let text = r#"
[[mix]]
name = "A"
id = "a"
[[mix.source]]
name = "Firefox"
match = "Firefox"
[[mix.source]]
name = "mpv"
match = "mpv"
[[mix.listen]]
name = "Headphones"
output = "hp"
"#;
        let dir = std::env::temp_dir().join(format!("tsunagi-ids-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("setup.toml");
        std::fs::write(&p, text).unwrap();
        let (s, gave) = load_with_ids(&p).unwrap();
        assert!(gave);
        let ids: Vec<u32> = s.mixes[0].sources.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(s.mixes[0].listen[0].id, 1);
        // Saved with its ids, it loads the same and needs nothing more.
        save(&p, &s).unwrap();
        let (again, gave) = load_with_ids(&p).unwrap();
        assert!(!gave);
        assert_eq!(again, s);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ids_stay_put_and_duplicates_get_new_ones() {
        let mut m = Mix::new("A", "a", MixKind::Output);
        for n in ["one", "two", "three"] {
            m.add_source(Source::new(n, n, MatchBy::App));
        }
        m.sources.remove(0);
        let ids: Vec<u32> = m.sources.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![2, 3], "the others keep their ids");
        assert_eq!(
            m.add_source(Source::new("four", "four", MatchBy::App)).id,
            4
        );
        // Copied by hand in the file: the second one gets a new id.
        let copy = m.sources[0].clone();
        m.sources.push(copy);
        assert!(m.fill_ids());
        let ids: Vec<u32> = m.sources.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![2, 3, 4, 1]);
        assert!(!m.fill_ids());
    }

    #[test]
    fn missing_file_is_empty_setup() {
        let s = load(Path::new("/nonexistent/tsunagi/setup.toml")).unwrap();
        assert!(s.mixes.is_empty());
    }

    #[test]
    fn bad_file_is_an_error() {
        let dir = std::env::temp_dir().join(format!("tsunagi-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("setup.toml");
        std::fs::write(&p, "[[mix]]\nname = 3\n").unwrap();
        assert!(load(&p).is_err());
        std::fs::write(&p, "[[mix]]\nname = \"A\"\nid = \"Bad Id\"\n").unwrap();
        assert!(load(&p).unwrap_err().contains("lowercase"));
        std::fs::write(&p, "[[mix]]\nname = \"A\"\nid = \"a\"\npairs = 9\n").unwrap();
        assert!(load(&p).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pairs_toggle_like_the_mockup() {
        let mut s = Source::new("Spotify", "spotify", MatchBy::App);
        assert_eq!(s.strip.pairs(), vec![1]);
        assert_eq!(s.strip.route_text(), "1 2");
        s.strip.toggle_pair(2);
        assert_eq!(s.strip.pairs(), vec![1, 2]);
        assert_eq!(s.strip.route_text(), "1 2 · 3 4");
        s.strip.toggle_pair(1);
        assert_eq!(s.strip.pairs(), vec![2]);
        assert_eq!(s.strip.left, vec![3]);
        assert_eq!(s.strip.right, vec![4]);
        s.strip.toggle_pair(2);
        assert_eq!(s.strip.route_text(), "nothing");
    }

    #[test]
    fn one_side_alone() {
        let mut s = Source::new("Firefox", "Firefox", MatchBy::App);
        s.strip.toggle_side(false, 3);
        assert_eq!(s.strip.left, vec![1, 3]);
        assert!(!s.strip.is_whole_pairs());
        assert_eq!(s.strip.route_text(), "L 1 3 · R 2");
        s.strip.toggle_side(false, 1);
        s.strip.toggle_side(true, 2);
        assert_eq!(s.strip.route_text(), "L 3 · R -");
    }

    #[test]
    fn removing_a_pair_unwires_it() {
        let mut s = sample();
        let m = &mut s.mixes[0];
        assert!(m.remove_pair());
        assert_eq!(m.pairs, 1);
        assert!(m.sources[1].strip.left.is_empty());
        assert_eq!(m.listen[0].strip.left, vec![1]);
        assert!(!m.remove_pair());
        for _ in 0..10 {
            m.add_pair();
        }
        assert_eq!(m.pairs, MAX_PAIRS);
    }

    #[test]
    fn mix_ids() {
        let mut s = Setup::default();
        assert_eq!(s.new_mix_id("Stream Mix"), "stream_mix");
        s.mixes
            .push(Mix::new("Stream Mix", "stream_mix", MixKind::Output));
        assert_eq!(s.new_mix_id("Stream  Mix!"), "stream_mix_2");
        assert_eq!(s.new_mix_id("配信"), "mix");
        assert_eq!(slug("  Meet Mic "), "meet_mic");
    }

    #[test]
    fn volume_curve() {
        assert_eq!(volume_to_linear(100), 1.0);
        assert!((volume_to_linear(50) - 0.125).abs() < 1e-6);
        assert_eq!(volume_to_linear(0), 0.0);
    }

    #[test]
    fn config_path_from_env() {
        // SAFETY: tests in this module don't read these variables concurrently
        // except this one.
        unsafe {
            std::env::set_var("TSUNAGI_CONFIG", "/tmp/x/setup.toml");
        }
        assert_eq!(default_path(), PathBuf::from("/tmp/x/setup.toml"));
        unsafe {
            std::env::remove_var("TSUNAGI_CONFIG");
        }
    }
}
