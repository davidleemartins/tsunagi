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
    #[serde(default, rename = "mix")]
    pub mixes: Vec<Mix>,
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
    /// The name it's matched on: an app's `application.name` or a node's `node.name`.
    #[serde(rename = "match")]
    pub match_name: String,
    #[serde(default)]
    pub by: MatchBy,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default = "hundred")]
    pub volume: u8,
    #[serde(default)]
    pub mute: bool,
    /// Mix channels (1-based) the source's left side goes to.
    #[serde(default)]
    pub left: Vec<u8>,
    /// Mix channels (1-based) the source's right side goes to.
    #[serde(default)]
    pub right: Vec<u8>,
    /// Left and right balance, -100 (left only) to 100 (right only).
    /// Saved only when it isn't in the middle.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub balance: i8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listen {
    pub name: String,
    /// The output's `node.name`.
    pub output: String,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default = "hundred")]
    pub volume: u8,
    #[serde(default)]
    pub mute: bool,
    /// Mix channels heard on the output's left side.
    #[serde(default)]
    pub left: Vec<u8>,
    /// Mix channels heard on the output's right side.
    #[serde(default)]
    pub right: Vec<u8>,
    /// Left and right balance, -100 (left only) to 100 (right only).
    /// Saved only when it isn't in the middle.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub balance: i8,
}

/// Anything with a left and right list of channels: sources and Listen on rows.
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

impl Sides for Source {
    fn sides(&self) -> (&Vec<u8>, &Vec<u8>) {
        (&self.left, &self.right)
    }
    fn sides_mut(&mut self) -> (&mut Vec<u8>, &mut Vec<u8>) {
        (&mut self.left, &mut self.right)
    }
}

impl Sides for Listen {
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
            match_name: match_name.to_string(),
            by,
            on: true,
            volume: 100,
            mute: false,
            left: vec![1],
            right: vec![2],
            balance: 0,
        }
    }
}

impl Listen {
    pub fn new(name: &str, output: &str) -> Listen {
        Listen {
            name: name.to_string(),
            output: output.to_string(),
            on: true,
            volume: 100,
            mute: false,
            left: vec![1],
            right: vec![2],
            balance: 0,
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
            s.trim(ch);
        }
        for l in &mut self.listen {
            l.trim(ch);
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
                .map(|s| (&s.name, s.balance))
                .chain(m.listen.iter().map(|l| (&l.name, l.balance)));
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
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Setup::default()),
        Err(e) => return Err(format!("couldn't read {}: {e}", path.display())),
    };
    let setup: Setup =
        toml::from_str(&text).map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
    setup
        .check()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(setup)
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
        m.sources
            .push(Source::new("Firefox", "Firefox", MatchBy::App));
        let mut mic = Source::new("Fake Mic", "fake_mic", MatchBy::Device);
        mic.left = vec![3];
        mic.right = vec![4];
        mic.volume = 85;
        m.sources.push(mic);
        let mut l = Listen::new("Headphones", "fake_headphones");
        l.left = vec![1, 3];
        l.right = vec![2, 4];
        m.listen.push(l);
        s.mixes.push(m);
        let mut off = Mix::new("Zoom Out", "zoom_out", MixKind::Mic);
        off.on = false;
        s.mixes.push(off);
        s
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
        assert_eq!(m.sources[0].volume, 100);
        assert_eq!(m.sources[0].by, MatchBy::App);
        assert!(m.sources[0].left.is_empty());
        assert!(!m.separate_tracks);
        assert_eq!(m.sources[0].balance, 0);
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
        s.mixes[0].sources[0].balance = -30;
        s.mixes[0].listen[0].balance = 100;
        let text = to_text(&s);
        assert!(text.contains("balance = -30"), "{text}");
        let back: Setup = toml::from_str(&text).unwrap();
        assert_eq!(back, s);
        assert!(back.check().is_ok());
        s.mixes[0].sources[0].balance = 101;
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
        assert_eq!(s.pairs(), vec![1]);
        assert_eq!(s.route_text(), "1 2");
        s.toggle_pair(2);
        assert_eq!(s.pairs(), vec![1, 2]);
        assert_eq!(s.route_text(), "1 2 · 3 4");
        s.toggle_pair(1);
        assert_eq!(s.pairs(), vec![2]);
        assert_eq!(s.left, vec![3]);
        assert_eq!(s.right, vec![4]);
        s.toggle_pair(2);
        assert_eq!(s.route_text(), "nothing");
    }

    #[test]
    fn one_side_alone() {
        let mut s = Source::new("Firefox", "Firefox", MatchBy::App);
        s.toggle_side(false, 3);
        assert_eq!(s.left, vec![1, 3]);
        assert!(!s.is_whole_pairs());
        assert_eq!(s.route_text(), "L 1 3 · R 2");
        s.toggle_side(false, 1);
        s.toggle_side(true, 2);
        assert_eq!(s.route_text(), "L 3 · R -");
    }

    #[test]
    fn removing_a_pair_unwires_it() {
        let mut s = sample();
        let m = &mut s.mixes[0];
        assert!(m.remove_pair());
        assert_eq!(m.pairs, 1);
        assert!(m.sources[1].left.is_empty());
        assert_eq!(m.listen[0].left, vec![1]);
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
