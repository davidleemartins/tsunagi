//! Tests for what keys do, and the sample used by the drawing tests.

use super::*;
use crate::graph::{Dir, Graph, Node, Port};
use crate::setup::{Listen, MatchBy, Mix, MixKind, Source};
use crossterm::event::KeyCode as Kc;
use std::path::PathBuf;

pub(crate) fn node(id: u32, name: &str, class: &str, desc: &str) -> Node {
    Node {
        id,
        name: name.into(),
        class: class.into(),
        description: desc.into(),
        ..Default::default()
    }
}

pub(crate) fn sample() -> App {
    let mut setup = Setup::default();
    let mut m = Mix::new("Stream Mix", "stream_mix", MixKind::Output);
    m.on = true;
    m.pairs = 2;
    m.add_source(Source::new("Firefox", "Firefox", MatchBy::App));
    let mut mic = Source::new("USB Mic", "alsa_input.usb", MatchBy::Device);
    mic.strip.left = vec![3];
    mic.strip.right = vec![4];
    mic.strip.volume = 85;
    m.add_source(mic);
    let mut hp = Listen::new("Headphones", "hp");
    hp.strip.left = vec![1, 3];
    hp.strip.right = vec![2, 4];
    hp.strip.volume = 70;
    m.add_listen(hp);
    setup.mixes.push(m);
    let mut app = App::new(setup, PathBuf::from("/nonexistent/setup.toml"));
    let mut g = Graph::default();
    g.nodes.insert(1, node(1, "hp", "Audio/Sink", "Headphones"));
    let mut ff = node(2, "ff", "Stream/Output/Audio", "");
    ff.app = "Firefox".into();
    g.nodes.insert(2, ff);
    for (id, n, ch, dir) in [
        (10, 1, "FL", Dir::In),
        (11, 1, "FR", Dir::In),
        (12, 2, "FL", Dir::Out),
        (13, 2, "FR", Dir::Out),
    ] {
        g.ports.insert(
            id,
            Port {
                id,
                node: n,
                dir,
                channel: ch.into(),
                name: ch.into(),
                index: id - 10,
                monitor: false,
            },
        );
    }
    app.snap.graph = g;
    app
}

pub(crate) fn press(app: &mut App, code: crossterm::event::KeyCode) {
    press_mod(app, code, crossterm::event::KeyModifiers::NONE);
}

pub(crate) fn press_mod(
    app: &mut App,
    code: crossterm::event::KeyCode,
    m: crossterm::event::KeyModifiers,
) {
    app.key(crossterm::event::KeyEvent::new(code, m));
}

#[test]
fn shift_steps_volume_by_one() {
    let mut app = sample();
    app.focus = Focus::Sources;
    app.cur[Focus::Sources.index()] = 0; // Firefox at 100
    press(&mut app, Kc::Char('-'));
    assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 95);
    press(&mut app, Kc::Char('_'));
    assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 94);
    press(&mut app, Kc::Char('+'));
    assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 95);
    press(&mut app, Kc::Char('='));
    assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 100);
    // Terminals that report shift with the plain key.
    press_mod(
        &mut app,
        Kc::Char('-'),
        crossterm::event::KeyModifiers::SHIFT,
    );
    assert_eq!(app.setup.mixes[0].sources[0].strip.volume, 99);
}

#[test]
fn sending_to_an_unheard_pair_says_so() {
    let mut app = sample();
    app.setup.mixes[0].listen[0].strip.left = vec![1];
    app.setup.mixes[0].listen[0].strip.right = vec![2];
    app.focus = Focus::Sources;
    app.cur[Focus::Sources.index()] = 0;
    press(&mut app, Kc::Char('3'));
    assert!(
        app.status.0.contains("Firefox now goes to 1 2 · 3 4"),
        "{:?}",
        app.status
    );
    assert!(
        app.status.1.starts_with("Nothing hears 3 4 yet"),
        "{:?}",
        app.status
    );
}

#[test]
fn mic_on_speakers_warns() {
    let mut app = sample();
    let mut mic = node(3, "alsa_input.usb", "Audio/Source", "USB Mic");
    mic.class = "Audio/Source".into();
    app.snap.graph.nodes.insert(3, mic);
    // "Headphones" in the name: no warning.
    assert_eq!(app.feedback_warning(), None);
    // A name that doesn't say: may feed back.
    app.snap.graph.nodes.get_mut(&1).unwrap().description = "Built-in Audio".into();
    app.snap.graph.nodes.get_mut(&1).unwrap().name = "alsa_output.pci".into();
    app.setup.mixes[0].listen[0].output = "alsa_output.pci".into();
    let w = app.feedback_warning().unwrap();
    assert!(w.0.contains("may feed back"), "{w:?}");
    // Speakers: will feed back.
    app.snap.graph.nodes.get_mut(&1).unwrap().description = "Desk Speakers".into();
    let w = app.feedback_warning().unwrap();
    assert!(w.0.contains("will feed back"), "{w:?}");
    // The mic on a pair the output doesn't hear: fine.
    app.setup.mixes[0].listen[0].strip.left = vec![1];
    app.setup.mixes[0].listen[0].strip.right = vec![2];
    assert_eq!(app.feedback_warning(), None);
    // Apps aren't mics.
    app.setup.mixes[0].listen[0].strip.left = vec![1, 3];
    app.setup.mixes[0].sources[1].strip.mute = true;
    assert_eq!(app.feedback_warning(), None);
}

#[test]
fn adding_a_pair_names_its_key() {
    let mut app = sample();
    press(&mut app, Kc::Char('c'));
    assert_eq!(app.status.0, "Added channels 5 6 to Stream Mix");
    assert!(app.status.1.starts_with("press 5 "), "{:?}", app.status);
}

/// The sample, saving to a file in a fresh temp folder.
fn sample_with_file(tag: &str) -> (App, PathBuf) {
    let dir = std::env::temp_dir().join(format!("tsunagi-ui-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = sample();
    app.path = dir.join("setup.toml");
    (app, dir)
}

#[test]
fn saves_after_a_pause_not_on_every_key() {
    let (mut app, dir) = sample_with_file("pause");
    app.focus = Focus::Sources;
    for _ in 0..10 {
        press(&mut app, Kc::Char('-'));
    }
    // Ten taps, nothing written yet.
    assert!(!app.path.exists());
    app.save_if_due();
    assert!(!app.path.exists(), "too soon");
    // Once the pause is over, one write with the last value.
    app.save_at = Some(Instant::now() - Duration::from_millis(1));
    app.save_if_due();
    let back = setup::load(&app.path).unwrap();
    assert_eq!(back.mixes[0].sources[0].strip.volume, 50);
    assert!(app.save_at.is_none());
    // Closing writes a change that's still waiting.
    press(&mut app, Kc::Char('='));
    app.save_now();
    let back = setup::load(&app.path).unwrap();
    assert_eq!(back.mixes[0].sources[0].strip.volume, 55);
    // Nothing waiting: closing doesn't write.
    std::fs::remove_file(&app.path).unwrap();
    app.save_now();
    assert!(!app.path.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn reset_deletes_the_file_and_drops_a_waiting_save() {
    let (mut app, dir) = sample_with_file("reset");
    app.save_at = Some(Instant::now());
    app.save_now();
    assert!(app.path.exists());
    press(&mut app, Kc::Char('o')); // a change that waits to be saved
    press(&mut app, Kc::Char('R'));
    assert_eq!(app.dialog, Some(Dialog::Reset { yes: false }));
    press(&mut app, Kc::Enter); // Cancel is picked first
    assert_eq!(app.setup.mixes.len(), 1);
    press(&mut app, Kc::Char('R'));
    press(&mut app, Kc::Char('y'));
    assert!(app.setup.mixes.is_empty());
    assert!(!app.path.exists());
    assert!(app.fix_defaults);
    // The change from before the reset must not bring the file back.
    app.save_now();
    app.save_if_due();
    assert!(!app.path.exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn delete_mix_from_the_keys() {
    let mut app = sample();
    app.new_mix("Call Mic", 1);
    assert_eq!(app.setup.mixes.len(), 2);
    assert_eq!(app.mix, 1);
    app.focus = Focus::Mixes;
    press(&mut app, Kc::Char('d'));
    press(&mut app, Kc::Char('n')); // n keeps it
    assert_eq!(app.setup.mixes.len(), 2);
    press(&mut app, Kc::Char('x')); // x asks too
    assert_eq!(app.dialog, Some(Dialog::DeleteMix { yes: false }));
    press(&mut app, Kc::Char('y'));
    assert_eq!(app.setup.mixes.len(), 1);
    assert_eq!(app.mix, 0);
    assert_eq!(app.status.0, "Deleted Call Mic");
    assert!(app.save_at.is_some() && app.apply);
}

#[test]
fn rename_types_and_keeps_the_pipewire_name() {
    let mut app = sample();
    press(&mut app, Kc::Char('e'));
    for _ in 0.."Mix".len() {
        press(&mut app, Kc::Backspace);
    }
    for c in "Show".chars() {
        press(&mut app, Kc::Char(c));
    }
    press(&mut app, Kc::Enter);
    let m = &app.setup.mixes[0];
    assert_eq!(m.name, "Stream Show");
    assert_eq!(m.id, "stream_mix");
    // Esc leaves the name alone, and an empty name isn't taken.
    press(&mut app, Kc::Char('e'));
    press(&mut app, Kc::Char('!'));
    press(&mut app, Kc::Esc);
    assert_eq!(app.setup.mixes[0].name, "Stream Show");
    press(&mut app, Kc::Char('e'));
    for _ in 0..20 {
        press(&mut app, Kc::Backspace);
    }
    press(&mut app, Kc::Enter);
    assert!(app.dialog.is_some(), "an empty name keeps the box open");
    press(&mut app, Kc::Esc);
    assert_eq!(app.setup.mixes[0].name, "Stream Show");
}

#[test]
fn taking_a_source_off_keeps_the_other_ids() {
    let mut app = sample();
    let ids: Vec<u32> = app.setup.mixes[0].sources.iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![1, 2]);
    app.focus = Focus::Sources;
    app.cur[Focus::Sources.index()] = 0;
    press(&mut app, Kc::Char('x'));
    let m = &app.setup.mixes[0];
    assert_eq!(m.sources.len(), 1);
    assert_eq!(
        (m.sources[0].name.as_str(), m.sources[0].id),
        ("USB Mic", 2)
    );
    assert_eq!(app.status.0, "Took Firefox off");
    // A source added later gets a new id, not the one that was freed.
    app.add_source(Pick {
        label: "mpv".into(),
        what: String::new(),
        match_name: "mpv".into(),
        by: MatchBy::App,
    });
    let ids: Vec<u32> = app.setup.mixes[0].sources.iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![2, 3]);
}

#[test]
fn on_mute_and_volume_stay_in_range() {
    let mut app = sample();
    app.focus = Focus::Listen;
    press(&mut app, Kc::Char('o'));
    assert!(!app.setup.mixes[0].listen[0].strip.on);
    assert_eq!(app.status.0, "Headphones is off");
    press(&mut app, Kc::Char('m'));
    assert!(app.setup.mixes[0].listen[0].strip.mute);
    press(&mut app, Kc::Char('m'));
    assert!(!app.setup.mixes[0].listen[0].strip.mute);
    for _ in 0..40 {
        press(&mut app, Kc::Char('-'));
    }
    assert_eq!(app.setup.mixes[0].listen[0].strip.volume, 0);
    for _ in 0..40 {
        press(&mut app, Kc::Char('='));
    }
    assert_eq!(app.setup.mixes[0].listen[0].strip.volume, MAX_VOLUME);
    // On the mix list, o turns the whole mix off and volume is the mix's.
    app.focus = Focus::Mixes;
    press(&mut app, Kc::Char('o'));
    assert!(!app.setup.mixes[0].on);
    press(&mut app, Kc::Char('-'));
    assert_eq!(app.setup.mixes[0].volume, 95);
}

#[test]
fn opened_sides_take_one_channel_and_esc_closes() {
    let mut app = sample();
    app.focus = Focus::Sources;
    app.cur[Focus::Sources.index()] = 0; // Firefox on 1 2
    press(&mut app, Kc::Enter);
    assert_eq!(app.open_source, Some(0));
    // Rows: Firefox, volume, balance, left, right.
    app.cur[Focus::Sources.index()] = 4; // right side
    press(&mut app, Kc::Char('4'));
    assert_eq!(app.setup.mixes[0].sources[0].strip.right, vec![2, 4]);
    assert_eq!(app.setup.mixes[0].sources[0].strip.left, vec![1]);
    press(&mut app, Kc::Char('x'));
    assert!(app.setup.mixes[0].sources[0].strip.right.is_empty());
    assert_eq!(app.status.0, "Firefox right side goes nowhere now");
    // A channel past the last pair says how many there are.
    press(&mut app, Kc::Char('9'));
    assert_eq!(app.status.0, "Stream Mix has 4 channels");
    // Esc closes the row and lands back on Firefox.
    press(&mut app, Kc::Esc);
    assert_eq!(app.open_source, None);
    assert_eq!(app.selected_source_row(), Some(Row::Item(0)));
    // On an output, x on a side says it hears nothing there.
    app.focus = Focus::Listen;
    press(&mut app, Kc::Enter);
    app.cur[Focus::Listen.index()] = 3; // left side
    press(&mut app, Kc::Char('x'));
    assert!(app.setup.mixes[0].listen[0].strip.left.is_empty());
    assert_eq!(app.status.0, "Headphones left side hears nothing now");
}

#[test]
fn quiet_meters_dont_ask_for_a_redraw() {
    let mut app = sample();
    let push = |app: &mut App, v: f32| {
        app.last_push = Instant::now() - Duration::from_millis(200);
        app.on_levels(HashMap::from([("m".to_string(), v)]))
    };
    // Too soon after the last push: kept for later, nothing to draw.
    app.last_push = Instant::now();
    assert!(!app.on_levels(HashMap::from([("m".to_string(), 0.5)])));
    // Filling up moves the meter, and so does the 0.5 leaving it.
    for _ in 0..=METER_HISTORY {
        assert!(push(&mut app, 0.0));
    }
    // A full meter of silence stays the same.
    assert!(!push(&mut app, 0.0));
    assert!(push(&mut app, 0.3));
    // A meter that went away is a change too.
    app.last_push = Instant::now() - Duration::from_millis(200);
    assert!(app.on_levels(HashMap::new()));
    assert!(app.levels.is_empty());
}
