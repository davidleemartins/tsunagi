//! What the engine has to change to match the setup, worked out without
//! touching PipeWire, so it can be tested on its own.
//!
//! The engine keeps track of what it made (mixes, loopbacks, meters,
//! links) and hands that in as [`Have`]. [`changes`] compares it with what
//! the setup asks for on the current graph and says what to drop, what to
//! make, and which volumes to set. The engine then does exactly that.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::graph::{self, Graph, LoopSpec};
use crate::setup::{MixKind, Setup};

/// Left and right volume (linear) and mute.
pub type Want = ([f32; 2], bool);

/// The parts of a mix that can't change without making the node again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixShape {
    pub kind: MixKind,
    pub channels: u8,
    pub separate_tracks: bool,
}

/// What the engine made and still holds.
#[derive(Clone, Debug, Default)]
pub struct Have {
    /// Mixes by mix id.
    pub mixes: HashMap<String, MixShape>,
    /// Loopbacks by name.
    pub loops: BTreeSet<String>,
    /// Level meters by node name.
    pub meters: BTreeSet<String>,
    /// Mixes being recorded right now, by mix id.
    pub recording: BTreeSet<String>,
    /// Links the engine made, as (output port, input port).
    pub links: BTreeSet<(u32, u32)>,
    /// Links that failed a moment ago, so they aren't tried again right away.
    pub failed: HashSet<(u32, u32)>,
}

/// A mix node to make.
#[derive(Clone, Debug, PartialEq)]
pub struct NewMix {
    pub id: String,
    pub node_name: String,
    pub description: String,
    pub media_class: &'static str,
    pub positions: String,
    pub shape: MixShape,
}

/// The volume a mix should have, once its node shows up.
#[derive(Clone, Debug, PartialEq)]
pub struct MixVolume {
    pub id: String,
    pub node_name: String,
    pub channels: u8,
    pub want: Want,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    /// Mixes to take away (turned off, deleted, or about to be made again).
    pub drop_mixes: Vec<String>,
    pub make_mixes: Vec<NewMix>,
    /// Every mix that's on, with its volume.
    pub mix_volumes: Vec<MixVolume>,
    pub drop_loops: Vec<String>,
    pub make_loops: Vec<String>,
    /// Every loopback that should exist, with its volumes.
    pub loop_volumes: Vec<LoopSpec>,
    pub drop_meters: Vec<String>,
    pub make_meters: Vec<String>,
    pub drop_links: Vec<(u32, u32)>,
    pub make_links: Vec<(u32, u32)>,
}

/// Channel names for a mix. Pairs past 1 2 are AUX, so calls and other
/// stereo apps hear only 1 2. With separate tracks on, they follow the usual
/// order for that many channels (quad, 5.1, 7.1), so apps that record 4, 6
/// or 8 channels get every pair, and stereo apps hear them all mixed.
/// Past 8 there's no usual layout, so the rest stay AUX.
pub fn positions(channels: u8, separate_tracks: bool) -> String {
    const LAYOUT: [&str; 8] = ["FL", "FR", "RL", "RR", "FC", "LFE", "SL", "SR"];
    let n = if separate_tracks { LAYOUT.len() } else { 2 };
    let v: Vec<String> = (0..channels as usize)
        .map(|i| match LAYOUT.get(i).filter(|_| i < n) {
            Some(n) => n.to_string(),
            None => format!("AUX{i}"),
        })
        .collect();
    format!("[ {} ]", v.join(" "))
}

/// Works out what to change. `graph` must already have our nodes marked.
pub fn changes(setup: &Setup, g: &Graph, have: &Have, wait_for_route: bool) -> Changes {
    let plan = graph::plan(setup, g, &have.links, &have.recording, wait_for_route);
    let mut c = Changes::default();

    // Mixes: drop the ones not wanted, remake the ones whose shape changed.
    let wanted: HashSet<&String> = plan.mixes.iter().collect();
    let mut drop: BTreeSet<String> = have
        .mixes
        .keys()
        .filter(|id| !wanted.contains(id))
        .cloned()
        .collect();
    for mix in setup.mixes.iter().filter(|m| m.on) {
        let shape = MixShape {
            kind: mix.kind,
            channels: mix.channels(),
            separate_tracks: mix.separate_tracks,
        };
        match have.mixes.get(&mix.id) {
            Some(s) if *s == shape => {}
            had => {
                if had.is_some() {
                    drop.insert(mix.id.clone());
                }
                c.make_mixes.push(NewMix {
                    id: mix.id.clone(),
                    node_name: mix.node_name(),
                    description: mix.name.clone(),
                    media_class: match mix.kind {
                        MixKind::Output => "Audio/Sink",
                        MixKind::Mic => "Audio/Source/Virtual",
                    },
                    positions: positions(shape.channels, shape.separate_tracks),
                    shape,
                });
            }
        }
        let v = crate::setup::volume_to_linear(mix.volume);
        c.mix_volumes.push(MixVolume {
            id: mix.id.clone(),
            node_name: mix.node_name(),
            channels: shape.channels,
            want: ([v, v], false),
        });
    }
    c.drop_mixes = drop.into_iter().collect();

    // Loopbacks, one per source and per output that hears the mix.
    let wanted: HashSet<&str> = plan.loops.iter().map(|l| l.name.as_str()).collect();
    c.drop_loops = have
        .loops
        .iter()
        .filter(|k| !wanted.contains(k.as_str()))
        .cloned()
        .collect();
    c.make_loops = plan
        .loops
        .iter()
        .filter(|l| !have.loops.contains(&l.name))
        .map(|l| l.name.clone())
        .collect();
    c.loop_volumes = plan.loops;

    // Meters.
    let wanted: HashSet<&String> = plan.meters.iter().collect();
    c.drop_meters = have
        .meters
        .iter()
        .filter(|k| !wanted.contains(k))
        .cloned()
        .collect();
    c.make_meters = plan
        .meters
        .iter()
        .filter(|m| !have.meters.contains(*m))
        .cloned()
        .collect();

    // Links: drop ours that aren't planned, make planned ones that don't
    // exist yet and whose ports are there.
    c.drop_links = have
        .links
        .iter()
        .filter(|k| !plan.links.contains(k))
        .copied()
        .collect();
    let existing: HashSet<(u32, u32)> = g.links.values().map(|l| (l.out_port, l.in_port)).collect();
    c.make_links = plan
        .links
        .iter()
        .filter(|k| !have.links.contains(k) && !existing.contains(k))
        .filter(|k| !have.failed.contains(k))
        .filter(|k| g.ports.contains_key(&k.0) && g.ports.contains_key(&k.1))
        .copied()
        .collect();
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::tests::G;
    use crate::setup::{Listen, MatchBy, Mix, Source};

    fn stream() -> Mix {
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        for n in ["Firefox", "mpv"] {
            m.add_source(Source::new(n, n, MatchBy::App));
        }
        m.add_listen(Listen::new("Headphones", "hp"));
        m
    }

    fn setup_with(m: Mix) -> Setup {
        Setup {
            version: 1,
            settings: Default::default(),
            mixes: vec![m],
        }
    }

    /// What the engine would hold after doing everything in `c`, with no
    /// failures. Links are left alone (they depend on the graph).
    fn after(mut have: Have, c: &Changes) -> Have {
        for id in &c.drop_mixes {
            have.mixes.remove(id);
        }
        for m in &c.make_mixes {
            have.mixes.insert(m.id.clone(), m.shape);
        }
        for l in &c.drop_loops {
            have.loops.remove(l);
        }
        have.loops.extend(c.make_loops.iter().cloned());
        for m in &c.drop_meters {
            have.meters.remove(m);
        }
        have.meters.extend(c.make_meters.iter().cloned());
        have
    }

    #[test]
    fn channel_positions() {
        assert_eq!(positions(2, false), "[ FL FR ]");
        assert_eq!(positions(4, false), "[ FL FR AUX2 AUX3 ]");
        assert_eq!(positions(2, true), "[ FL FR ]");
        assert_eq!(positions(4, true), "[ FL FR RL RR ]");
        assert_eq!(positions(6, true), "[ FL FR RL RR FC LFE ]");
        assert_eq!(positions(8, true), "[ FL FR RL RR FC LFE SL SR ]");
        assert_eq!(
            positions(10, true),
            "[ FL FR RL RR FC LFE SL SR AUX8 AUX9 ]"
        );
    }

    #[test]
    fn from_nothing_makes_everything_once() {
        let setup = setup_with(stream());
        let g = Graph::default();
        let c = changes(&setup, &g, &Have::default(), false);
        assert_eq!(c.make_mixes.len(), 1);
        let m = &c.make_mixes[0];
        assert_eq!(m.node_name, "tsunagi.stream");
        assert_eq!(m.media_class, "Audio/Sink");
        assert_eq!(m.positions, "[ FL FR ]");
        assert_eq!(
            c.make_loops,
            [
                "tsunagi.stream.src1",
                "tsunagi.stream.src2",
                "tsunagi.stream.listen1"
            ]
        );
        assert!(c.make_meters.contains(&"tsunagi.stream.src1.meter".into()));
        // Nothing to link until the nodes show up.
        assert!(c.make_links.is_empty());
        assert!(c.drop_mixes.is_empty() && c.drop_loops.is_empty());
        // Once made, the same setup asks for nothing new.
        let have = after(Have::default(), &c);
        let again = changes(&setup, &g, &have, false);
        assert!(again.make_mixes.is_empty(), "{again:?}");
        assert!(again.make_loops.is_empty() && again.make_meters.is_empty());
        assert!(again.drop_mixes.is_empty() && again.drop_loops.is_empty());
        // Volumes are still listed every time, for nodes that show up late.
        assert_eq!(again.mix_volumes.len(), 1);
        assert_eq!(again.loop_volumes.len(), 3);
    }

    #[test]
    fn taking_a_source_off_drops_only_its_loopback_and_meter() {
        let mut m = stream();
        let g = Graph::default();
        let have = after(
            Have::default(),
            &changes(&setup_with(m.clone()), &g, &Have::default(), false),
        );
        m.sources.remove(0); // Firefox
        let c = changes(&setup_with(m), &g, &have, false);
        assert_eq!(c.drop_loops, ["tsunagi.stream.src1"]);
        assert_eq!(c.drop_meters, ["tsunagi.stream.src1.meter"]);
        assert!(c.make_loops.is_empty() && c.make_meters.is_empty());
        assert!(c.drop_mixes.is_empty() && c.make_mixes.is_empty());
    }

    #[test]
    fn new_pairs_or_tracks_remake_the_mix_but_volume_doesnt() {
        let mut m = stream();
        let g = Graph::default();
        let have = after(
            Have::default(),
            &changes(&setup_with(m.clone()), &g, &Have::default(), false),
        );
        m.volume = 50;
        let c = changes(&setup_with(m.clone()), &g, &have, false);
        assert!(c.drop_mixes.is_empty() && c.make_mixes.is_empty());
        let v = crate::setup::volume_to_linear(50);
        assert_eq!(c.mix_volumes[0].want, ([v, v], false));

        m.pairs = 2;
        let c = changes(&setup_with(m.clone()), &g, &have, false);
        assert_eq!(c.drop_mixes, ["stream"]);
        assert_eq!(c.make_mixes[0].positions, "[ FL FR AUX2 AUX3 ]");
        // The loopbacks stay; only the mix node is new.
        assert!(c.drop_loops.is_empty() && c.make_loops.is_empty());

        let have = after(have, &c);
        m.separate_tracks = true;
        let c = changes(&setup_with(m), &g, &have, false);
        assert_eq!(c.drop_mixes, ["stream"]);
        assert_eq!(c.make_mixes[0].positions, "[ FL FR RL RR ]");
    }

    #[test]
    fn turning_a_mix_off_drops_all_of_it() {
        let mut m = stream();
        let g = Graph::default();
        let have = after(
            Have::default(),
            &changes(&setup_with(m.clone()), &g, &Have::default(), false),
        );
        m.on = false;
        let c = changes(&setup_with(m), &g, &have, false);
        assert_eq!(c.drop_mixes, ["stream"]);
        assert_eq!(c.drop_loops.len(), 3);
        assert_eq!(c.drop_meters.len(), have.meters.len());
        assert!(c.make_mixes.is_empty() && c.mix_volumes.is_empty());
        // A deleted mix goes the same way.
        let c = changes(&Setup::default(), &g, &have, false);
        assert_eq!(c.drop_mixes, ["stream"]);
        assert_eq!(c.drop_loops.len(), 3);
    }

    #[test]
    fn links_only_ours_go_and_only_missing_ones_are_made() {
        let mut t = G::new();
        let (ins, mons) = t.mix("tsunagi.stream", 2);
        let ff = t.node("firefox-1", "Firefox", "Stream/Output/Audio", false);
        let (fl, fr) = t.stereo_out(ff);
        let (lin, lout) = t.looper("tsunagi.stream.src1");
        // Someone else already linked Firefox's left side to our loopback.
        t.link(fl, lin.0, false);
        let mut m = Mix::new("Stream", "stream", MixKind::Output);
        m.add_source(Source::new("Firefox", "Firefox", MatchBy::App));
        let setup = setup_with(m);

        let mut have = Have::default();
        // A link we made earlier that the plan no longer wants.
        have.links.insert((999, 998));
        // One that failed a moment ago.
        have.failed.insert((lout.1, ins[1]));
        let c = changes(&setup, &t.g, &have, false);
        assert_eq!(c.drop_links, [(999, 998)]);
        let made: BTreeSet<_> = c.make_links.iter().copied().collect();
        let want: BTreeSet<_> = [(fr, lin.1), (lout.0, ins[0])].into();
        assert_eq!(made, want, "not the existing one, not the failed one");

        // A link someone else made is never ours to drop.
        let other = t.node("obs", "OBS", "Stream/Input/Audio", false);
        let (oin, _) = t.stereo_in(other);
        t.link(mons[0], oin, false);
        let c = changes(&setup, &t.g, &Have::default(), false);
        assert!(c.drop_links.is_empty());
    }
}
