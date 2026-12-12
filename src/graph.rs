//! A copy of the parts of PipeWire's graph that Tsunagi cares about, and the
//! plan: which links should exist for a setup. The plan is plain data in and
//! plain data out, so it's tested without PipeWire.

use crate::setup::{MatchBy, Mix, MixKind, NODE_PREFIX, Setup};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    pub id: u32,
    pub name: String,
    pub app: String,
    pub class: String,
    pub description: String,
    pub media_name: String,
    pub client: Option<u32>,
    /// Made by this running Tsunagi.
    pub ours: bool,
    /// Has `tsunagi.made-by` set, so some Tsunagi made it (this one or another).
    pub tsunagi: bool,
    /// priority.session, used to pick a device when resetting defaults.
    pub priority: i32,
}

/// What an output is, as far as its PipeWire names tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Headphones,
    Speakers,
    /// Can't tell: a built-in card plays on speakers or headphones,
    /// depending on what's plugged in.
    Unknown,
}

impl Node {
    /// Headphones or speakers, judged from the names PipeWire gives the
    /// output. Built-in sound and most Bluetooth names don't say, so those
    /// are Unknown.
    pub fn output_kind(&self) -> OutputKind {
        let text = format!("{} {}", self.name, self.description).to_lowercase();
        const PHONES: [&str; 6] = [
            "headphone",
            "headset",
            "earphone",
            "earbud",
            "airpods",
            "hands-free",
        ];
        if PHONES.iter().any(|w| text.contains(w)) {
            OutputKind::Headphones
        } else if text.contains("speaker") {
            OutputKind::Speakers
        } else {
            OutputKind::Unknown
        }
    }

    pub fn is_stream_out(&self) -> bool {
        self.class == "Stream/Output/Audio"
    }
    pub fn is_sink(&self) -> bool {
        self.class == "Audio/Sink" || self.class == "Audio/Duplex"
    }
    pub fn is_source(&self) -> bool {
        self.class.starts_with("Audio/Source")
    }
    /// Something a person would call a device: speakers, mics, other mixes.
    pub fn is_device(&self) -> bool {
        self.is_sink() || self.is_source()
    }
    /// A name for people: the description, or the app name, or node.name.
    pub fn label(&self) -> &str {
        if !self.description.is_empty() {
            &self.description
        } else if !self.app.is_empty() {
            &self.app
        } else {
            &self.name
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    In,
    Out,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    pub id: u32,
    pub node: u32,
    pub dir: Dir,
    /// `audio.channel`, like FL, FR or MONO.
    pub channel: String,
    pub name: String,
    /// `port.id`: the port's number within its node and direction.
    pub index: u32,
    pub monitor: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub id: u32,
    pub out_node: u32,
    pub out_port: u32,
    pub in_node: u32,
    pub in_port: u32,
    pub client: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub nodes: BTreeMap<u32, Node>,
    pub ports: BTreeMap<u32, Port>,
    pub links: BTreeMap<u32, Link>,
    /// From the "default" metadata.
    pub default_sink: Option<String>,
    pub default_source: Option<String>,
    pub configured_sink: Option<String>,
    pub configured_source: Option<String>,
}

/// Which side of a two-channel loopback a channel belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Both,
    Neither,
}

/// Matches channels by name: FL goes left, FR goes right, and only a port
/// that really says MONO goes to both sides.
pub fn side_of(channel: &str) -> Side {
    match channel {
        "FL" | "RL" | "SL" | "FLC" | "FLW" | "FLH" | "RLC" | "TFL" | "TRL" | "BLC" => Side::Left,
        "FR" | "RR" | "SR" | "FRC" | "FRW" | "FRH" | "RRC" | "TFR" | "TRR" | "BRC" => Side::Right,
        "MONO" => Side::Both,
        _ => Side::Neither,
    }
}

impl Graph {
    pub fn node_by_name(&self, name: &str) -> Option<&Node> {
        self.nodes.values().find(|n| n.name == name)
    }

    pub fn ports_of(&self, node: u32, dir: Dir) -> Vec<&Port> {
        let mut v: Vec<&Port> = self
            .ports
            .values()
            .filter(|p| p.node == node && p.dir == dir)
            .collect();
        v.sort_by_key(|p| (p.monitor, p.index, p.id));
        v
    }

    /// The output ports that carry a node's sound: a sink's monitor ports,
    /// or everyone else's ordinary output ports. A virtual mic made from a
    /// null sink marks its capture ports as monitors, so a node with only
    /// monitor ports uses those.
    pub fn sound_outputs(&self, node: &Node) -> Vec<&Port> {
        let outs = self.ports_of(node.id, Dir::Out);
        if node.is_sink() {
            return outs.into_iter().filter(|p| p.monitor).collect();
        }
        let plain: Vec<&Port> = outs.iter().copied().filter(|p| !p.monitor).collect();
        if plain.is_empty() { outs } else { plain }
    }

    /// Input ports that aren't monitors (a node only has those anyway).
    pub fn sound_inputs(&self, node: &Node) -> Vec<&Port> {
        self.ports_of(node.id, Dir::In)
            .into_iter()
            .filter(|p| !p.monitor)
            .collect()
    }

    /// Which side a port of this node goes to. A node with just one
    /// output port counts as mono, whatever its channel says.
    pub fn port_side(&self, node: &Node, port: &Port) -> Side {
        let s = side_of(&port.channel);
        if s == Side::Neither && self.sound_outputs(node).len() == 1 {
            return Side::Both;
        }
        s
    }

    /// Nodes a source matches right now. Never our own helper nodes.
    pub fn matches(&self, by: MatchBy, name: &str) -> Vec<&Node> {
        self.nodes
            .values()
            .filter(|n| {
                if n.name.starts_with(NODE_PREFIX) && n.tsunagi && !is_mix_node(&n.name) {
                    return false;
                }
                match by {
                    MatchBy::App => n.is_stream_out() && (n.app == name || n.name == name),
                    MatchBy::Device => n.is_device() && n.name == name,
                }
            })
            .collect()
    }

    /// True when a link was made by WirePlumber or another program, not us.
    pub fn is_foreign(&self, l: &Link, ours: &BTreeSet<(u32, u32)>) -> bool {
        !ours.contains(&(l.out_port, l.in_port))
            && !l
                .client
                .is_some_and(|c| self.nodes.values().any(|n| n.ours && n.client == Some(c)))
    }

    /// Streams that were sent into this mix by WirePlumber or the user's own
    /// sound settings: "Apps sent here".
    pub fn apps_sent_here(&self, mix_node: &str, ours: &BTreeSet<(u32, u32)>) -> Vec<&Node> {
        let Some(m) = self.node_by_name(mix_node) else {
            return vec![];
        };
        let mut seen = BTreeSet::new();
        let mut out = vec![];
        for l in self.links.values() {
            if l.in_node == m.id
                && self.is_foreign(l, ours)
                && seen.insert(l.out_node)
                && let Some(n) = self.nodes.get(&l.out_node)
                && !n.ours
            {
                out.push(n);
            }
        }
        out
    }
}

/// Mix nodes are `tsunagi.ID`; helper nodes have more dots after that.
pub fn is_mix_node(name: &str) -> bool {
    name.strip_prefix(NODE_PREFIX)
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('.'))
}

/// The loopback that carries one source into one mix, with its own volume.
pub fn source_loop_name(mix: &Mix, id: u32) -> String {
    format!("{}.src{}", mix.node_name(), id)
}

/// The loopback that carries a mix to an output you listen on.
pub fn listen_loop_name(mix: &Mix, id: u32) -> String {
    format!("{}.listen{}", mix.node_name(), id)
}

pub fn meter_name(mix: &Mix) -> String {
    format!("{}.meter", mix.node_name())
}

/// The meter that shows how loud one source is, after its volume.
pub fn source_meter_name(mix: &Mix, id: u32) -> String {
    format!("{}.meter", source_loop_name(mix, id))
}

/// Links every port in `from` to a stereo meter: odd channels to its left,
/// even channels to its right.
/// The node that records a mix.
pub fn rec_name(mix: &Mix) -> String {
    format!("{}.rec", mix.node_name())
}

fn link_meter(p: &mut Plan, g: &Graph, from: &[&Port], meter: &str) {
    let Some(m) = g.node_by_name(meter).filter(|n| n.ours) else {
        return;
    };
    let ins = g.sound_inputs(m);
    let l = ins.iter().find(|p| p.channel == "FL").map(|p| p.id);
    let r = ins.iter().find(|p| p.channel == "FR").map(|p| p.id);
    for port in from {
        let left = match port.channel.as_str() {
            "FL" => true,
            "FR" => false,
            _ => port.index % 2 == 0,
        };
        if let Some(t) = if left { l } else { r } {
            p.links.insert((port.id, t));
        }
    }
}

/// Left and right linear volumes from a volume (0-150 %) and a balance.
pub fn side_volumes(volume: u8, balance: i8) -> [f32; 2] {
    let v = crate::setup::volume_to_linear(volume);
    let (l, r) = crate::setup::balance_gains(balance);
    [v * l, v * r]
}

/// One small loopback inside Tsunagi's process: `NAME.in` takes sound in,
/// `NAME.out` sends it on, at the given volume.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopSpec {
    pub name: String,
    /// Left and right volume (linear), so balance can tip one side down.
    pub volume: [f32; 2],
    pub mute: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Mixes that should exist, by mix id.
    pub mixes: Vec<String>,
    pub loops: Vec<LoopSpec>,
    /// Level meters that should exist, by node name.
    pub meters: Vec<String>,
    /// (output port, input port) pairs that should be linked.
    pub links: BTreeSet<(u32, u32)>,
}

/// Works out what should exist for this setup on this graph.
///
/// `ours` is the set of links Tsunagi already made, so they aren't mistaken
/// for an app's own route. With `wait_for_route`, a stream is only linked
/// after WirePlumber has given it its normal route.
pub fn plan(
    setup: &Setup,
    g: &Graph,
    ours: &BTreeSet<(u32, u32)>,
    recording: &BTreeSet<String>,
    wait_for_route: bool,
) -> Plan {
    let mut p = Plan::default();
    for mix in setup.mixes.iter().filter(|m| m.on) {
        p.mixes.push(mix.id.clone());
        let mix_node = g.node_by_name(&mix.node_name()).filter(|n| n.ours);
        let mix_inputs: Vec<&Port> = mix_node.map(|n| g.sound_inputs(n)).unwrap_or_default();
        let mix_outputs: Vec<&Port> = mix_node
            .map(|n| match mix.kind {
                MixKind::Output => g
                    .ports_of(n.id, Dir::Out)
                    .into_iter()
                    .filter(|p| p.monitor)
                    .collect(),
                MixKind::Mic => g.sound_outputs(n),
            })
            .unwrap_or_default();
        let channel_port = |ports: &[&Port], ch: u8| {
            ports
                .iter()
                .find(|p| p.index + 1 == ch as u32)
                .map(|p| p.id)
        };
        p.meters.push(meter_name(mix));
        link_meter(&mut p, g, &mix_outputs, &meter_name(mix));
        // The recorder takes every channel, each to its own input.
        if recording.contains(&mix.id)
            && let Some(r) = g.node_by_name(&rec_name(mix)).filter(|n| n.ours)
        {
            let ins = g.sound_inputs(r);
            for ch in 1..=mix.channels() {
                if let (Some(o), Some(i)) = (
                    channel_port(&mix_outputs, ch),
                    ins.iter().find(|p| p.index + 1 == ch as u32),
                ) {
                    p.links.insert((o, i.id));
                }
            }
        }

        for src in &mix.sources {
            if !src.strip.on {
                continue;
            }
            let name = source_loop_name(mix, src.id);
            p.loops.push(LoopSpec {
                name: name.clone(),
                volume: side_volumes(src.strip.volume, src.strip.balance),
                mute: src.strip.mute,
            });
            p.meters.push(source_meter_name(mix, src.id));
            let (Some(lin), Some(lout)) = (
                g.node_by_name(&format!("{name}.in")).filter(|n| n.ours),
                g.node_by_name(&format!("{name}.out")).filter(|n| n.ours),
            ) else {
                continue;
            };
            let lin_ports = g.sound_inputs(lin);
            let lin_l = lin_ports.iter().find(|p| p.channel == "FL").map(|p| p.id);
            let lin_r = lin_ports.iter().find(|p| p.channel == "FR").map(|p| p.id);
            for node in g.matches(src.by, &src.match_name) {
                if node.id == lin.id || mix_node.is_some_and(|m| m.id == node.id) {
                    continue;
                }
                if wait_for_route && node.is_stream_out() {
                    let routed = g
                        .links
                        .values()
                        .any(|l| l.out_node == node.id && g.is_foreign(l, ours));
                    if !routed {
                        continue;
                    }
                }
                for port in g.sound_outputs(node) {
                    let side = g.port_side(node, port);
                    if matches!(side, Side::Left | Side::Both)
                        && let Some(t) = lin_l
                    {
                        p.links.insert((port.id, t));
                    }
                    if matches!(side, Side::Right | Side::Both)
                        && let Some(t) = lin_r
                    {
                        p.links.insert((port.id, t));
                    }
                }
            }
            let lout_ports = g.sound_outputs(lout);
            link_meter(&mut p, g, &lout_ports, &source_meter_name(mix, src.id));
            for out in lout_ports {
                let chans = match out.channel.as_str() {
                    "FL" => &src.strip.left,
                    "FR" => &src.strip.right,
                    _ => continue,
                };
                for ch in chans {
                    if let Some(t) = channel_port(&mix_inputs, *ch) {
                        p.links.insert((out.id, t));
                    }
                }
            }
        }

        for l in &mix.listen {
            if !l.strip.on {
                continue;
            }
            let name = listen_loop_name(mix, l.id);
            p.loops.push(LoopSpec {
                name: name.clone(),
                volume: side_volumes(l.strip.volume, l.strip.balance),
                mute: l.strip.mute,
            });
            let (Some(lin), Some(lout)) = (
                g.node_by_name(&format!("{name}.in")).filter(|n| n.ours),
                g.node_by_name(&format!("{name}.out")).filter(|n| n.ours),
            ) else {
                continue;
            };
            let lin_ports = g.sound_inputs(lin);
            let lin_l = lin_ports.iter().find(|p| p.channel == "FL").map(|p| p.id);
            let lin_r = lin_ports.iter().find(|p| p.channel == "FR").map(|p| p.id);
            for ch in &l.strip.left {
                if let (Some(o), Some(t)) = (channel_port(&mix_outputs, *ch), lin_l) {
                    p.links.insert((o, t));
                }
            }
            for ch in &l.strip.right {
                if let (Some(o), Some(t)) = (channel_port(&mix_outputs, *ch), lin_r) {
                    p.links.insert((o, t));
                }
            }
            let Some(output) = g.node_by_name(&l.output) else {
                continue;
            };
            let targets = g.sound_inputs(output);
            for out in g.sound_outputs(lout) {
                for t in &targets {
                    let ts = side_of(&t.channel);
                    let ts = if ts == Side::Neither && targets.len() == 1 {
                        Side::Both
                    } else {
                        ts
                    };
                    let hit = match out.channel.as_str() {
                        "FL" => matches!(ts, Side::Left | Side::Both),
                        "FR" => matches!(ts, Side::Right | Side::Both),
                        _ => false,
                    };
                    if hit {
                        p.links.insert((out.id, t.id));
                    }
                }
            }
        }
    }
    p
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::setup::{Listen, Source};

    /// A tiny graph builder for tests.
    pub(crate) struct G {
        pub(crate) g: Graph,
        next: u32,
    }

    impl G {
        pub(crate) fn new() -> G {
            G {
                g: Graph::default(),
                next: 100,
            }
        }
        pub(crate) fn node(&mut self, name: &str, app: &str, class: &str, ours: bool) -> u32 {
            self.next += 1;
            let id = self.next;
            self.g.nodes.insert(
                id,
                Node {
                    id,
                    name: name.into(),
                    app: app.into(),
                    class: class.into(),
                    client: Some(if ours { 1 } else { 2 }),
                    ours,
                    tsunagi: ours,
                    ..Default::default()
                },
            );
            id
        }
        pub(crate) fn port(
            &mut self,
            node: u32,
            dir: Dir,
            ch: &str,
            index: u32,
            monitor: bool,
        ) -> u32 {
            self.next += 1;
            let id = self.next;
            let prefix = match (dir, monitor) {
                (Dir::Out, true) => "monitor",
                (Dir::Out, false) => "output",
                (Dir::In, _) => "input",
            };
            self.g.ports.insert(
                id,
                Port {
                    id,
                    node,
                    dir,
                    channel: ch.into(),
                    name: format!("{prefix}_{ch}"),
                    index,
                    monitor,
                },
            );
            id
        }
        pub(crate) fn stereo_out(&mut self, node: u32) -> (u32, u32) {
            (
                self.port(node, Dir::Out, "FL", 0, false),
                self.port(node, Dir::Out, "FR", 1, false),
            )
        }
        pub(crate) fn stereo_in(&mut self, node: u32) -> (u32, u32) {
            (
                self.port(node, Dir::In, "FL", 0, false),
                self.port(node, Dir::In, "FR", 1, false),
            )
        }
        pub(crate) fn link(&mut self, o: u32, i: u32, ours: bool) -> u32 {
            self.next += 1;
            let id = self.next;
            let on = self.g.ports[&o].node;
            let inn = self.g.ports[&i].node;
            self.g.links.insert(
                id,
                Link {
                    id,
                    out_node: on,
                    out_port: o,
                    in_node: inn,
                    in_port: i,
                    client: Some(if ours { 1 } else { 2 }),
                },
            );
            id
        }
        /// A mix with `channels` inputs and monitors.
        pub(crate) fn mix(&mut self, name: &str, channels: u32) -> (Vec<u32>, Vec<u32>) {
            let n = self.node(name, "", "Audio/Sink", true);
            let names = ["FL", "FR", "RL", "RR", "FC", "LFE"];
            let ins = (0..channels)
                .map(|i| self.port(n, Dir::In, names[i as usize], i, false))
                .collect();
            let mons = (0..channels)
                .map(|i| self.port(n, Dir::Out, names[i as usize], i, true))
                .collect();
            (ins, mons)
        }
        pub(crate) fn looper(&mut self, name: &str) -> ((u32, u32), (u32, u32)) {
            let i = self.node(&format!("{name}.in"), "", "Stream/Input/Audio", true);
            let o = self.node(&format!("{name}.out"), "", "Stream/Output/Audio", true);
            (self.stereo_in(i), self.stereo_out(o))
        }
    }

    fn setup_with(mix: Mix) -> Setup {
        Setup {
            version: 1,
            settings: Default::default(),
            mixes: vec![mix],
        }
    }

    #[test]
    fn firefox_to_one_two() {
        let mut t = G::new();
        let (ins, _) = t.mix("tsunagi.stream", 2);
        let ff = t.node("firefox-1", "Firefox", "Stream/Output/Audio", false);
        let (fl, fr) = t.stereo_out(ff);
        let (lin, lout) = t.looper("tsunagi.stream.src1");
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        m.add_source(Source::new("Firefox", "Firefox", MatchBy::App));
        let p = plan(
            &setup_with(m),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        assert_eq!(p.mixes, vec!["stream"]);
        assert_eq!(p.loops.len(), 1);
        let want: BTreeSet<_> =
            [(fl, lin.0), (fr, lin.1), (lout.0, ins[0]), (lout.1, ins[1])].into();
        assert_eq!(p.links, want);
    }

    #[test]
    fn two_pairs_and_every_firefox_stream() {
        let mut t = G::new();
        let (ins, _) = t.mix("tsunagi.stream", 4);
        let a = t.node("firefox-a", "Firefox", "Stream/Output/Audio", false);
        let b = t.node("firefox-b", "Firefox", "Stream/Output/Audio", false);
        let (afl, afr) = t.stereo_out(a);
        let (bfl, bfr) = t.stereo_out(b);
        let (lin, lout) = t.looper("tsunagi.stream.src1");
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        m.pairs = 2;
        let mut s = Source::new("Firefox", "Firefox", MatchBy::App);
        crate::setup::Sides::toggle_pair(&mut s.strip, 2);
        m.add_source(s);
        let p = plan(
            &setup_with(m),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        for x in [(afl, lin.0), (afr, lin.1), (bfl, lin.0), (bfr, lin.1)] {
            assert!(p.links.contains(&x));
        }
        // left goes to 1 and 3, right to 2 and 4: four links out of the loopback
        for x in [
            (lout.0, ins[0]),
            (lout.0, ins[2]),
            (lout.1, ins[1]),
            (lout.1, ins[3]),
        ] {
            assert!(p.links.contains(&x), "{x:?}");
        }
        assert_eq!(p.links.len(), 8);
    }

    #[test]
    fn mono_mic_goes_to_both_sides_and_fl_never_crosses() {
        let mut t = G::new();
        t.mix("tsunagi.meet", 2);
        let mic = t.node("alsa_input.usb-mic", "", "Audio/Source", false);
        let m0 = t.port(mic, Dir::Out, "MONO", 0, false);
        let (lin, _) = t.looper("tsunagi.meet.src1");
        let mut m = Mix::new("Meet", "meet", MixKind::Mic);
        m.add_source(Source::new("Mic", "alsa_input.usb-mic", MatchBy::Device));
        let p = plan(
            &setup_with(m),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        assert!(p.links.contains(&(m0, lin.0)));
        assert!(p.links.contains(&(m0, lin.1)));
    }

    #[test]
    fn surround_center_is_left_alone() {
        let mut t = G::new();
        t.mix("tsunagi.s", 2);
        let n = t.node("movie", "mpv", "Stream/Output/Audio", false);
        let (fl, fr) = t.stereo_out(n);
        let fc = t.port(n, Dir::Out, "FC", 2, false);
        let (lin, _) = t.looper("tsunagi.s.src1");
        let mut m = Mix::new("S", "s", MixKind::Output);
        m.add_source(Source::new("mpv", "mpv", MatchBy::App));
        let p = plan(
            &setup_with(m),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        assert!(p.links.contains(&(fl, lin.0)));
        assert!(p.links.contains(&(fr, lin.1)));
        assert!(!p.links.iter().any(|(o, _)| *o == fc));
        assert!(!p.links.contains(&(fl, lin.1)));
    }

    #[test]
    fn listen_on_headphones() {
        let mut t = G::new();
        let (_, mons) = t.mix("tsunagi.stream", 4);
        let hp = t.node("fake_headphones", "", "Audio/Sink", false);
        let (hl, hr) = t.stereo_in(hp);
        let (lin, lout) = t.looper("tsunagi.stream.listen1");
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        m.pairs = 2;
        let mut l = Listen::new("Headphones", "fake_headphones");
        l.strip.left = vec![1, 3];
        l.strip.right = vec![2, 4];
        m.add_listen(l);
        let p = plan(
            &setup_with(m),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        let want: BTreeSet<_> = [
            (mons[0], lin.0),
            (mons[2], lin.0),
            (mons[1], lin.1),
            (mons[3], lin.1),
            (lout.0, hl),
            (lout.1, hr),
        ]
        .into();
        assert_eq!(p.links, want);
    }

    #[test]
    fn off_things_make_nothing() {
        let mut t = G::new();
        t.mix("tsunagi.stream", 2);
        let ff = t.node("f", "Firefox", "Stream/Output/Audio", false);
        t.stereo_out(ff);
        t.looper("tsunagi.stream.src1");
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        let mut s = Source::new("Firefox", "Firefox", MatchBy::App);
        s.strip.on = false;
        m.add_source(s);
        let p = plan(
            &setup_with(m.clone()),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        assert!(p.links.is_empty() && p.loops.is_empty());
        m.on = false;
        let p = plan(
            &setup_with(m),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        assert!(p.mixes.is_empty());
    }

    #[test]
    fn wait_for_route_waits_for_wireplumber() {
        let mut t = G::new();
        t.mix("tsunagi.stream", 2);
        let ff = t.node("f", "Firefox", "Stream/Output/Audio", false);
        let (fl, fr) = t.stereo_out(ff);
        t.looper("tsunagi.stream.src1");
        let hp = t.node("fake_headphones", "", "Audio/Sink", false);
        let (hl, hr) = t.stereo_in(hp);
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        m.add_source(Source::new("Firefox", "Firefox", MatchBy::App));
        let s = setup_with(m);
        let p = plan(&s, &t.g, &BTreeSet::new(), &BTreeSet::new(), true);
        assert!(!p.links.iter().any(|(o, _)| *o == fl));
        t.link(fl, hl, false);
        t.link(fr, hr, false);
        let p = plan(&s, &t.g, &BTreeSet::new(), &BTreeSet::new(), true);
        assert!(p.links.iter().any(|(o, _)| *o == fl));
    }

    #[test]
    fn apps_sent_here() {
        let mut t = G::new();
        let (ins, _) = t.mix("tsunagi.stream", 2);
        let vlc = t.node("vlc", "VLC media player", "Stream/Output/Audio", false);
        let (vl, vr) = t.stereo_out(vlc);
        t.link(vl, ins[0], false);
        t.link(vr, ins[1], false);
        let names: Vec<_> =
            t.g.apps_sent_here("tsunagi.stream", &BTreeSet::new())
                .iter()
                .map(|n| n.app.clone())
                .collect();
        assert_eq!(names, vec!["VLC media player"]);
    }

    #[test]
    fn mix_names() {
        assert!(is_mix_node("tsunagi.stream_mix"));
        assert!(!is_mix_node("tsunagi.stream_mix.src0.in"));
        assert!(!is_mix_node("tsunagi."));
        assert!(!is_mix_node("alsa_output.x"));
    }

    #[test]
    fn another_mix_can_be_a_source() {
        let mut t = G::new();
        let (ins, _) = t.mix("tsunagi.stream", 2);
        let other = t.node("tsunagi.podcast", "", "Audio/Sink", true);
        let ml = t.port(other, Dir::Out, "FL", 0, true);
        let _mr = t.port(other, Dir::Out, "FR", 1, true);
        t.port(other, Dir::In, "FL", 0, false);
        let (lin, lout) = t.looper("tsunagi.stream.src1");
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        m.add_source(Source::new("Podcast", "tsunagi.podcast", MatchBy::Device));
        let p = plan(
            &setup_with(m),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        assert!(p.links.contains(&(ml, lin.0)));
        assert!(p.links.contains(&(lout.0, ins[0])));
    }

    #[test]
    fn taking_a_source_off_leaves_the_others_on_their_loopbacks() {
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        for n in ["Firefox", "mpv", "Spotify"] {
            m.add_source(Source::new(n, n, MatchBy::App));
        }
        let t = G::new();
        let before = plan(
            &setup_with(m.clone()),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        m.sources.remove(0);
        let after = plan(
            &setup_with(m),
            &t.g,
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
        );
        let names = |p: &Plan| p.loops.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(&before),
            [
                "tsunagi.stream.src1",
                "tsunagi.stream.src2",
                "tsunagi.stream.src3"
            ]
        );
        assert_eq!(
            names(&after),
            ["tsunagi.stream.src2", "tsunagi.stream.src3"]
        );
        assert!(
            after
                .meters
                .contains(&"tsunagi.stream.src2.meter".to_string())
        );
        assert!(
            !after
                .meters
                .contains(&"tsunagi.stream.src1.meter".to_string())
        );
    }
}
