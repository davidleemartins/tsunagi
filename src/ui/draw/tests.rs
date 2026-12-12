//! Tests for the drawn screen.

use super::*;

#[test]
fn wide_screen_draws_all_columns() {
    let app = sample();
    let t = draw(&app, 116, 29).text();
    let title = format!("Tsunagi patchbay (v{})", env!("CARGO_PKG_VERSION"));
    assert!(t.contains(&title), "{t}");
    assert!(t.contains("Stream Mix"));
    assert!(t.contains("Firefox"));
    assert!(t.contains("USB Mic"));
    assert!(t.contains("┌─ 1 2"));
    assert!(t.contains("┌─ 3 4"));
    assert!(t.contains("hears all"), "{t}");
    assert!(t.contains("Record"), "{t}");
    assert!(t.contains("Your mixes are back: 1 on"));
    for line in t.lines() {
        assert!(line.chars().count() <= 116);
    }
}

#[test]
fn narrow_and_tiny_screens() {
    let app = sample();
    let t = draw(&app, 80, 24).text();
    assert!(t.contains("GOES INTO IT"), "{t}");
    assert!(t.contains("Stream Mix · output"), "{t}");
    assert!(t.contains("1 in"), "{t}");
    let t = draw(&app, 50, 10).text();
    assert!(t.contains("bigger"), "{t}");
}

#[test]
fn details_draw_wires() {
    let mut app = sample();
    app.details = true;
    let t = draw(&app, 116, 29).text();
    assert!(t.contains("pipewire names"), "{t}");
    assert!(t.contains("tsunagi.stream_mix"), "{t}");
    assert!(t.contains("● 1 left"), "{t}");
    assert!(t.contains('┐') || t.contains('┘'), "{t}");
}

#[test]
fn dialogs_fit() {
    let mut app = sample();
    for d in [
        Dialog::Help { sel: 0, edit: None },
        Dialog::Close { yes: true },
        Dialog::Reset { yes: false },
        Dialog::DeleteMix { yes: false },
        Dialog::Pair { pair: 1, sel: 0 },
        Dialog::NewMix {
            name: "Podcast".into(),
            mic: true,
            devices: true,
            row: 2,
        },
        Dialog::SwitchKind { yes: false },
        Dialog::Route {
            src: true,
            item: 0,
            sel: 0,
            sides: false,
            before: (vec![1], vec![2]),
        },
        Dialog::Route {
            src: false,
            item: 0,
            sel: 2,
            sides: true,
            before: (vec![1], vec![2]),
        },
    ] {
        app.dialog = Some(d);
        for (w, h) in [(116, 29), (80, 24), (70, 20)] {
            let t = draw(&app, w, h).text();
            assert_eq!(t.lines().count(), h as usize);
        }
    }
}

#[test]
fn hears_reads_like_words() {
    let mut l = Listen::new("x", "y");
    assert_eq!(hears_text(&l), "1 2");
    l.strip.left = vec![1, 3];
    l.strip.right = vec![2, 4];
    assert_eq!(hears_text(&l), "1 2 and 3 4");
    l.strip.right = vec![2];
    assert_eq!(hears_text(&l), "1 2 and 3");
    l.strip.left.clear();
    l.strip.right.clear();
    assert_eq!(hears_text(&l), "nothing");
}

use crate::ui::tests::{press, press_mod, sample};
use crossterm::event::KeyCode as Kc;

#[test]
fn dialog_buttons_move_and_pick() {
    let mut app = sample();
    // Delete starts on Keep: ⏎ keeps the mix.
    app.dialog = Some(Dialog::DeleteMix { yes: false });
    press(&mut app, Kc::Enter);
    assert_eq!(app.setup.mixes.len(), 1);
    assert!(app.dialog.is_none());
    // → moves to Delete, ⏎ deletes.
    app.dialog = Some(Dialog::DeleteMix { yes: false });
    press(&mut app, Kc::Right);
    assert_eq!(app.dialog, Some(Dialog::DeleteMix { yes: true }));
    let t = draw(&app, 116, 29).text();
    assert!(t.contains("[ Delete ]"), "{t}");
    press(&mut app, Kc::Tab);
    assert_eq!(app.dialog, Some(Dialog::DeleteMix { yes: false }));
    press(&mut app, Kc::Left);
    press(&mut app, Kc::Enter);
    assert!(app.setup.mixes.is_empty());
    // Close starts on Close; ← then ⏎ stays.
    let mut app = sample();
    app.dialog = Some(Dialog::Close { yes: true });
    press(&mut app, Kc::Left);
    press(&mut app, Kc::Enter);
    assert!(!app.quit && app.dialog.is_none());
    app.dialog = Some(Dialog::Close { yes: true });
    press(&mut app, Kc::Char('y'));
    assert!(app.quit);
    // Reset: esc cancels even with Reset picked.
    let mut app = sample();
    app.dialog = Some(Dialog::Reset { yes: false });
    press(&mut app, Kc::Right);
    press(&mut app, Kc::Esc);
    assert_eq!(app.setup.mixes.len(), 1);
}

#[test]
fn opened_row_shows_volume_and_balance() {
    let mut app = sample();
    app.focus = Focus::Sources;
    app.cur[Focus::Sources.index()] = 1; // USB Mic
    press(&mut app, Kc::Enter);
    let rows = app.source_rows();
    assert_eq!(
        &rows[1..7],
        &[
            Row::Item(1),
            Row::Level(1),
            Row::Balance(1),
            Row::Side(1, false),
            Row::Side(1, true),
            Row::Add
        ]
    );
    let t = draw(&app, 116, 29).text();
    assert!(t.contains("85%  m mute  o on"), "{t}");
    assert!(t.contains("L ────●──── R  middle"), "{t}");
    // Balance row: → moves right, shift → by 1, b back to the middle.
    app.cur[Focus::Sources.index()] = 3;
    press(&mut app, Kc::Right);
    assert_eq!(app.setup.mixes[0].sources[1].strip.balance, 5);
    press_mod(&mut app, Kc::Right, crossterm::event::KeyModifiers::SHIFT);
    assert_eq!(app.setup.mixes[0].sources[1].strip.balance, 6);
    assert_eq!(app.focus, Focus::Sources, "arrows don't leave the row");
    let t = draw(&app, 116, 29).text();
    assert!(t.contains("6% right"), "{t}");
    press(&mut app, Kc::Char('b'));
    assert_eq!(app.setup.mixes[0].sources[1].strip.balance, 0);
    for _ in 0..30 {
        press(&mut app, Kc::Left);
    }
    assert_eq!(app.setup.mixes[0].sources[1].strip.balance, -100);
    assert!(draw(&app, 80, 24).text().contains("USB Mic"));
    // m and o work on the volume row.
    app.cur[Focus::Sources.index()] = 2;
    press(&mut app, Kc::Char('m'));
    assert!(app.setup.mixes[0].sources[1].strip.mute);
    let t = draw(&app, 116, 29).text();
    assert!(t.contains("m muted"), "{t}");
}

#[test]
fn pair_list_ticks_sources_and_outputs() {
    let mut app = sample();
    app.focus = Focus::Channels;
    app.cur[Focus::Channels.index()] = 1; // pair 3 4
    press(&mut app, Kc::Enter);
    assert_eq!(app.dialog, Some(Dialog::Pair { pair: 2, sel: 0 }));
    let t = draw(&app, 116, 29).text();
    assert!(t.contains("Channels 3 4"), "{t}");
    assert!(t.contains("[ ] Firefox"), "{t}");
    assert!(t.contains("[x] USB Mic"), "{t}");
    assert!(t.contains("[x] Headphones"), "{t}");
    press(&mut app, Kc::Char(' '));
    assert_eq!(app.setup.mixes[0].sources[0].strip.left, vec![1, 3]);
    assert_eq!(app.setup.mixes[0].sources[0].strip.right, vec![2, 4]);
    press(&mut app, Kc::Down);
    press(&mut app, Kc::Down);
    press(&mut app, Kc::Char(' ')); // Headphones stop hearing 3 4
    assert_eq!(app.setup.mixes[0].listen[0].strip.left, vec![1]);
    // Now nothing hears 3 4.
    press(&mut app, Kc::Esc);
    let t = draw(&app, 116, 29).text();
    assert!(t.contains("not heard"), "{t}");
    assert!(crate::ui::pair_unheard(&app.setup.mixes[0], 2));
    app.setup.mixes[0].separate_tracks = true;
    assert!(!crate::ui::pair_unheard(&app.setup.mixes[0], 2));
}

#[test]
fn footer_follows_the_row() {
    let mut app = sample();
    app.focus = Focus::Sources;
    app.cur[Focus::Sources.index()] = 0;
    let t = draw(&app, 130, 29).text();
    assert!(!t.contains("1-9 channel"), "{t}");
    assert!(t.contains("? keys & settings"), "{t}");
    assert!(t.contains("x remove"), "{t}");
    assert!(t.contains("m mute"), "{t}");
    app.focus = Focus::Listen;
    app.cur[Focus::Listen.index()] = 0;
    let t = draw(&app, 130, 29).text();
    assert!(t.contains("x remove"), "{t}");
    let t = draw(&app, 80, 24).text();
    assert!(t.contains("? help"), "{t}");
    app.focus = Focus::Channels;
    let t = draw(&app, 116, 29).text();
    assert!(t.contains("⏎ what's in it"), "{t}");
}

#[test]
fn long_names_get_the_room() {
    let mut app = sample();
    app.setup.mixes[0].sources[1].name = "Built-in Audio Analog Stereo".into();
    app.setup.mixes[0].listen[0].name = "Built-in Audio Analog Stereo".into();
    let t = draw(&app, 140, 29).text();
    assert_eq!(t.matches("Built-in Audio Analog Stereo").count(), 2, "{t}");
}

#[test]
fn details_say_separate_tracks() {
    let mut app = sample();
    app.details = true;
    assert!(draw(&app, 116, 29).text().contains("Separate tracks: off"));
    app.setup.mixes[0].separate_tracks = true;
    assert!(draw(&app, 116, 29).text().contains("Separate tracks: on"));
}

#[test]
fn bars_follow_db() {
    assert_eq!(bar(0.0), '▁');
    assert_eq!(bar(1.0), '█');
    assert_eq!(bar(0.001), '▁');
}
