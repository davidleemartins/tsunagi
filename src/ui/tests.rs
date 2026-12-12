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
    app.new_mix("Call Mic", true, true);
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

#[test]
fn right_goes_onto_the_channels_then_on() {
    let mut app = sample();
    app.focus = Focus::Sources;
    app.cur[Focus::Sources.index()] = 1; // USB Mic
    press(&mut app, Kc::Right);
    assert_eq!(app.focus, Focus::Sources);
    assert!(app.on_chan());
    assert_eq!(app.status.0, "USB Mic goes to 3 4");
    // ↑ keeps the cursor on the channels of the row above.
    press(&mut app, Kc::Up);
    assert!(app.on_chan());
    // x does nothing there: it would take the whole source off.
    press(&mut app, Kc::Char('x'));
    assert_eq!(app.setup.mixes[0].sources.len(), 2);
    // Number keys still work on the channels.
    press(&mut app, Kc::Char('3'));
    assert_eq!(app.setup.mixes[0].sources[0].strip.left, vec![1, 3]);
    press(&mut app, Kc::Left);
    assert!(!app.on_chan());
    assert_eq!(app.focus, Focus::Sources);
    press(&mut app, Kc::Right);
    press(&mut app, Kc::Right);
    assert_eq!(app.focus, Focus::Channels);
    // ← from Channels lands on the channels of the source.
    press(&mut app, Kc::Left);
    assert_eq!(app.focus, Focus::Sources);
    assert!(app.on_chan());
    // Tab jumps straight across.
    press(&mut app, Kc::Tab);
    assert_eq!(app.focus, Focus::Channels);
    assert!(!app.chan);
}

#[test]
fn enter_on_the_channels_opens_the_list() {
    let mut app = sample();
    app.focus = Focus::Sources;
    app.cur[Focus::Sources.index()] = 1; // USB Mic on 3 4
    press(&mut app, Kc::Right);
    press(&mut app, Kc::Enter);
    assert_eq!(
        app.dialog,
        Some(Dialog::Route {
            src: true,
            item: 1,
            sel: 1,
            sides: false,
            before: (vec![3], vec![4]),
        })
    );
    let t = crate::ui::draw::draw(&app, 116, 29).text();
    assert!(t.contains("USB Mic goes to"), "{t}");
    assert!(t.contains("[✓] 3 4"), "{t}");
    assert!(t.contains("only this"), "{t}");
    assert!(t.contains("also Firefox"), "{t}");
    // Tick 1 2 too, then esc puts it back.
    press(&mut app, Kc::Up);
    press(&mut app, Kc::Char(' '));
    assert_eq!(app.setup.mixes[0].sources[1].strip.left, vec![1, 3]);
    press(&mut app, Kc::Esc);
    assert!(app.dialog.is_none());
    assert_eq!(app.setup.mixes[0].sources[1].strip.left, vec![3]);
    assert_eq!(app.status.0, "USB Mic goes to 3 4 again");
    // Tick and ⏎ keeps it.
    press(&mut app, Kc::Enter);
    press(&mut app, Kc::Up);
    press(&mut app, Kc::Char(' '));
    press(&mut app, Kc::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.setup.mixes[0].sources[1].strip.left, vec![1, 3]);
    assert!(app.save_at.is_some());
}

#[test]
fn the_list_adds_pairs_and_does_sides() {
    let mut app = sample();
    app.focus = Focus::Sources;
    press(&mut app, Kc::Right);
    press(&mut app, Kc::Enter); // Firefox, on 1 2
    // Lines: 1 2, 3 4, + add a pair, Left and right…
    for _ in 0..2 {
        press(&mut app, Kc::Down);
    }
    press(&mut app, Kc::Char(' '));
    assert_eq!(app.setup.mixes[0].pairs, 3);
    assert!(matches!(app.dialog, Some(Dialog::Route { sel: 2, .. })));
    press(&mut app, Kc::Char(' ')); // tick the new 5 6
    assert_eq!(app.setup.mixes[0].sources[0].strip.left, vec![1, 5]);
    // Switch to sides: left 1 3 5, right 2 4 6, then back.
    for _ in 0..3 {
        press(&mut app, Kc::Down);
    }
    press(&mut app, Kc::Enter);
    assert!(matches!(
        app.dialog,
        Some(Dialog::Route {
            sides: true,
            sel: 0,
            ..
        })
    ));
    press(&mut app, Kc::Char(' ')); // left 1 off
    assert_eq!(app.setup.mixes[0].sources[0].strip.left, vec![5]);
    for _ in 0..3 {
        press(&mut app, Kc::Down);
    }
    press(&mut app, Kc::Char(' ')); // right 2 off
    assert_eq!(app.setup.mixes[0].sources[0].strip.right, vec![6]);
    let t = crate::ui::draw::draw(&app, 80, 24).text();
    assert!(t.contains("LEFT GOES TO"), "{t}");
    assert!(t.contains("Back to pairs"), "{t}");
}

#[test]
fn outputs_pick_channels_from_the_hears_line() {
    let mut app = sample();
    app.focus = Focus::Listen;
    press(&mut app, Kc::Right);
    assert!(app.on_chan());
    assert_eq!(app.status.0, "Headphones hears 1 2 · 3 4");
    press(&mut app, Kc::Enter);
    let t = crate::ui::draw::draw(&app, 116, 29).text();
    assert!(t.contains("Headphones hears"), "{t}");
    assert!(t.contains("Firefox"), "{t}");
    // An opened output has no hears line, so → goes on to the next column.
    app.dialog = None;
    app.chan = false;
    app.open_listen = Some(0);
    press(&mut app, Kc::Right);
    assert_eq!(app.focus, Focus::Mixes);
}

#[test]
fn arrows_move_the_volume_slider() {
    let mut app = sample();
    app.focus = Focus::Sources;
    app.open_source = Some(1);
    app.cur[Focus::Sources.index()] = 2; // USB Mic's volume line
    press(&mut app, Kc::Right);
    assert_eq!(app.setup.mixes[0].sources[1].strip.volume, 90);
    press_mod(&mut app, Kc::Left, crossterm::event::KeyModifiers::SHIFT);
    assert_eq!(app.setup.mixes[0].sources[1].strip.volume, 89);
    press(&mut app, Kc::Char('-'));
    assert_eq!(app.setup.mixes[0].sources[1].strip.volume, 84);
    assert_eq!(app.focus, Focus::Sources);
    let t = crate::ui::draw::draw(&app, 116, 29).text();
    assert!(t.contains('●') && t.contains("84%"), "{t}");
}

#[test]
fn new_mix_asks_output_or_mic_and_what_to_start_with() {
    let mut app = sample();
    app.snap.graph.default_sink = Some("hp".into());
    app.snap
        .graph
        .nodes
        .insert(5, node(5, "alsa_input.usb", "Audio/Source", "USB Mic"));
    app.snap.graph.default_source = Some("alsa_input.usb".into());
    // A mic that starts empty: not possible before.
    press(&mut app, Kc::Char('n'));
    press(&mut app, Kc::Down);
    press(&mut app, Kc::Down);
    press(&mut app, Kc::Char(' ')); // a mic
    press(&mut app, Kc::Down);
    press(&mut app, Kc::Char(' ')); // nothing
    let t = crate::ui::draw::draw(&app, 116, 29).text();
    assert!(t.contains("your mic, USB Mic, goes into it"), "{t}");
    press(&mut app, Kc::Enter);
    let m = app.current().unwrap();
    assert_eq!(m.kind, MixKind::Mic);
    assert!(m.sources.is_empty() && m.listen.is_empty());
    // The default: an output heard on your speakers.
    press(&mut app, Kc::Char('n'));
    press(&mut app, Kc::Enter);
    let m = app.current().unwrap();
    assert_eq!(m.kind, MixKind::Output);
    assert_eq!(m.listen[0].output, "hp");
    // A mic with your devices has your mic in it.
    app.new_mix("Calls", true, true);
    let m = app.current().unwrap();
    assert_eq!(m.sources[0].match_name, "alsa_input.usb");
    // Typing a space in the name works on the name line.
    press(&mut app, Kc::Char('n'));
    if let Some(Dialog::NewMix { name, .. }) = &mut app.dialog {
        name.clear();
    }
    for c in "My Mix".chars() {
        press(&mut app, Kc::Char(c));
    }
    assert!(matches!(&app.dialog, Some(Dialog::NewMix { name, .. }) if name == "My Mix"));
}

#[test]
fn s_switches_output_and_mic_in_details() {
    let mut app = sample();
    press(&mut app, Kc::Char('s'));
    assert!(app.dialog.is_none());
    assert!(app.status.0.starts_with("s switches"));
    app.details = true;
    press(&mut app, Kc::Char('s'));
    assert_eq!(app.dialog, Some(Dialog::SwitchKind { yes: false }));
    let t = crate::ui::draw::draw(&app, 116, 29).text();
    assert!(t.contains("Make Stream Mix a mic?"), "{t}");
    press(&mut app, Kc::Enter); // Cancel is picked first
    assert_eq!(app.setup.mixes[0].kind, MixKind::Output);
    press(&mut app, Kc::Char('s'));
    press(&mut app, Kc::Char('y'));
    assert_eq!(app.setup.mixes[0].kind, MixKind::Mic);
    assert_eq!(app.status.0, "Stream Mix is a mic now");
    assert!(app.apply);
}

/// A podcast: a mono USB mic, the caller in Firefox, music and sound
/// effects, each on a pair, all heard on headphones.
pub(crate) fn podcast() -> App {
    let mut setup = Setup::default();
    setup.settings.record_folder = std::env::temp_dir()
        .join(format!("tsunagi-rec-test-{}", std::process::id()))
        .to_string_lossy()
        .into_owned();
    let mut m = Mix::new("Podcast", "podcast", MixKind::Output);
    m.on = true;
    m.pairs = 4;
    let src = |name: &str, what: &str, by: MatchBy, ch: u8| {
        let mut s = Source::new(name, what, by);
        s.strip.left = vec![ch];
        s.strip.right = vec![ch + 1];
        s
    };
    m.add_source(src("My mic", "alsa_input.usb", MatchBy::Device, 1));
    m.add_source(src("Caller", "Firefox", MatchBy::App, 3));
    m.add_source(src("Music", "Strawberry", MatchBy::App, 5));
    m.add_source(src("Sound effects", "mpv", MatchBy::App, 7));
    let mut hp = Listen::new("Headphones", "hp");
    hp.strip.left = vec![1, 3, 5, 7];
    hp.strip.right = vec![2, 4, 6, 8];
    m.add_listen(hp);
    setup.mixes.push(m);
    let mut app = App::new(setup, PathBuf::from("/nonexistent/setup.toml"));
    let mut g = Graph::default();
    g.nodes.insert(1, node(1, "hp", "Audio/Sink", "Headphones"));
    g.nodes
        .insert(5, node(5, "alsa_input.usb", "Audio/Source", "USB Mic"));
    for (id, app_name) in [(2, "Firefox"), (3, "Strawberry"), (4, "mpv")] {
        let mut n = node(id, &format!("s{id}"), "Stream/Output/Audio", "");
        n.app = app_name.into();
        g.nodes.insert(id, n);
    }
    g.ports.insert(
        50,
        Port {
            id: 50,
            node: 5,
            dir: Dir::Out,
            channel: "MONO".into(),
            name: "capture_MONO".into(),
            index: 0,
            monitor: false,
        },
    );
    app.snap.graph = g;
    app
}

#[test]
fn record_box_lists_one_file_per_pair() {
    let mut app = podcast();
    app.focus = Focus::Listen;
    // Headphones, Record, + add.
    assert_eq!(app.listen_rows(), vec![Row::Item(0), Row::Record, Row::Add]);
    app.cur[Focus::Listen.index()] = 1;
    press(&mut app, Kc::Enter);
    assert_eq!(app.dialog, Some(Dialog::Record { sel: 2, yes: true }));
    let v = rec::view(&app, &app.setup.mixes[0]);
    let files: Vec<&str> = v.rows.iter().map(|r| r.file.as_str()).collect();
    assert_eq!(
        files,
        ["My mic.wav", "Caller.wav", "Music.wav", "Sound effects.wav"]
    );
    assert!(v.rows[0].mono && !v.rows[1].mono);
    assert!(v.rows.iter().all(|r| !r.silent));
    assert_eq!(v.mixed_file, "Podcast.wav");
    // The folder isn't there yet: the only warning.
    assert_eq!(v.warnings.len(), 1, "{:?}", v.warnings);
    assert!(v.warnings[0].contains("isn't there yet"));
    for (w, h) in [(116, 29), (80, 24)] {
        let t = crate::ui::draw::draw(&app, w, h).text();
        assert!(t.contains("Record Podcast"), "{t}");
        assert!(t.contains("Sound effects.wav"), "{t}");
        assert!(t.contains("Start recording"), "{t}");
    }
}

#[test]
fn record_box_warns_but_never_blocks() {
    let mut app = podcast();
    {
        let m = &mut app.setup.mixes[0];
        // Sound effects onto the music's pair; jingles that aren't playing.
        m.sources[3].strip.left = vec![5];
        m.sources[3].strip.right = vec![6];
        let mut j = Source::new("Jingles", "Jingle Player", MatchBy::App);
        j.strip.left = vec![7];
        j.strip.right = vec![8];
        m.add_source(j);
        m.listen.clear();
    }
    let v = rec::view(&app, &app.setup.mixes[0]);
    let w = v.warnings.join("\n");
    assert!(w.contains("Music and Sound effects share 5 6"), "{w}");
    assert!(
        w.contains("Jingles isn't playing, so the 7 8 file is silent"),
        "{w}"
    );
    assert!(w.contains("Nothing in Listen on hears"), "{w}");
    assert!(v.rows[3].silent);
    // Every warning still fits at 80 × 24, or says there are more.
    app.dialog = Some(Dialog::Record { sel: 2, yes: true });
    let t = crate::ui::draw::draw(&app, 80, 24).text();
    assert!(t.contains("Start recording"), "{t}");
    assert!(
        t.contains("more warnings") || t.contains("isn't there yet"),
        "{t}"
    );
}

#[test]
fn starting_and_stopping_a_recording() {
    let mut app = podcast();
    app.open_record(); // ⏎ on the Record row
    press(&mut app, Kc::Up); // the mixed file tick
    press(&mut app, Kc::Char(' '));
    assert!(app.rec_mixed);
    press(&mut app, Kc::Enter);
    assert!(app.dialog.is_none());
    let Some(Cmd::Record { mix_id, plan }) = app.cmds.pop() else {
        panic!("no record command")
    };
    assert_eq!(mix_id, "podcast");
    assert_eq!(plan.channels, 8);
    assert_eq!(plan.files.len(), 5);
    assert_eq!(
        plan.files[0].take,
        crate::record::Take::Pair {
            pair: 1,
            mono: true
        }
    );
    assert_eq!(plan.files[4].take, crate::record::Take::Mixed);
    app.on_recording(Ok(()));
    assert!(app.status.0.starts_with("Recording Podcast: 5 files"));
    // Things that would remake the mix wait.
    for k in ['c', 't', 'd'] {
        press(&mut app, Kc::Char(k));
        assert_eq!(app.status.0, "Stop recording first");
        assert!(app.dialog.is_none());
    }
    assert_eq!(app.setup.mixes[0].pairs, 4);
    app.on_rec_news(crate::record::News::Progress {
        secs: 724.0,
        bytes: 1_000_000,
    });
    app.on_rec_news(crate::record::News::TooLoud {
        pair: 1,
        secs: 723.0,
    });
    assert!(
        app.status
            .0
            .starts_with("⚠ My mic on 1 2 hit the top at 12:03")
    );
    let t = crate::ui::draw::draw(&app, 116, 29).text();
    assert!(t.contains("● REC 12:04"), "{t}");
    assert!(t.contains("too loud"), "{t}");
    assert!(t.contains("5 files, r stops"), "{t}");
    // r asks first, and Keep going is picked.
    press(&mut app, Kc::Char('r'));
    assert_eq!(app.dialog, Some(Dialog::StopRec { yes: false }));
    let t = crate::ui::draw::draw(&app, 80, 24).text();
    assert!(t.contains("12 minutes so far"), "{t}");
    assert!(t.contains("Podcast.wav (everything mixed)"), "{t}");
    press(&mut app, Kc::Enter);
    assert!(app.rec.is_some());
    press(&mut app, Kc::Char('r'));
    press(&mut app, Kc::Char('y'));
    assert!(matches!(app.cmds.pop(), Some(Cmd::StopRecord)));
    app.on_rec_news(crate::record::News::Done {
        files: vec![PathBuf::from("a"); 5],
        secs: 2537.0,
        bytes: 1_600_000_000,
        dropped: 0,
    });
    assert!(app.rec.is_none());
    assert!(
        app.status.0.starts_with("Saved 5 files in"),
        "{:?}",
        app.status
    );
    assert_eq!(app.status.1, "42 min 17 s, 1.6 GB");
}

#[test]
fn a_failed_start_says_why() {
    let mut app = podcast();
    // r starts right away, with the last choices.
    press(&mut app, Kc::Char('r'));
    assert!(app.dialog.is_none());
    assert!(matches!(app.cmds.last(), Some(Cmd::Record { .. })));
    app.on_recording(Err("can't write to ~/x: not allowed".into()));
    assert!(app.rec.is_none());
    assert!(app.status.0.contains("not allowed"));
}
