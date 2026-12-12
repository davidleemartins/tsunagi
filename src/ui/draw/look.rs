//! `cargo test --lib look -- --nocapture --ignored` prints the screens.
use super::*;

#[test]
#[ignore]
fn print_screens() {
    let mut app = crate::ui::tests::sample();
    for (w, h, details) in [(116, 29, false), (116, 29, true), (80, 24, false)] {
        app.details = details;
        println!("{}", draw(&app, w, h).text());
    }
    // An opened source and an opened output.
    app.focus = Focus::Sources;
    app.open_source = Some(1);
    app.open_listen = Some(0);
    app.cur[Focus::Sources.index()] = 3;
    for (w, h) in [(116, 29), (80, 24)] {
        println!("{}", draw(&app, w, h).text());
    }
    app.open_source = None;
    app.open_listen = None;
    app.focus = Focus::Channels;
    app.dialog = Some(Dialog::Pair { pair: 2, sel: 1 });
    println!("{}", draw(&app, 116, 29).text());
    app.dialog = None;
    app.details = false;
    for d in [
        Dialog::Help { sel: 0, edit: None },
        Dialog::Close { yes: true },
        Dialog::Reset { yes: false },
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
        println!("{}", draw(&app, 116, 29).text());
    }
}

/// `cargo test --lib look_rec -- --nocapture --ignored`: the recording screens.
#[test]
#[ignore]
fn look_rec() {
    let mut app = crate::ui::tests::podcast();
    app.focus = Focus::Listen;
    app.cur[Focus::Listen.index()] = 1;
    for (w, h) in [(116, 29), (80, 24)] {
        println!("{}", draw(&app, w, h).text());
        app.dialog = Some(Dialog::Record { sel: 2, yes: true });
        println!("{}", draw(&app, w, h).text());
        app.dialog = None;
    }
    // With every warning.
    let mut b = app.setup.clone();
    b.mixes[0].sources[3].strip.left = vec![5];
    b.mixes[0].sources[3].strip.right = vec![6];
    let mut j = crate::setup::Source::new("Jingles", "Jingle Player", MatchBy::App);
    j.strip.left = vec![7];
    j.strip.right = vec![8];
    b.mixes[0].add_source(j);
    b.mixes[0].listen.clear();
    let keep = std::mem::replace(&mut app.setup, b);
    app.dialog = Some(Dialog::Record { sel: 0, yes: true });
    for (w, h) in [(116, 29), (80, 24)] {
        println!("{}", draw(&app, w, h).text());
    }
    app.setup = keep;
    app.dialog = None;
    // Recording.
    app.key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('r'),
    ));
    app.key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    app.on_recording(Ok(()));
    app.on_rec_news(crate::record::News::Progress {
        secs: 724.0,
        bytes: 1_000_000_000,
    });
    app.on_rec_news(crate::record::News::TooLoud {
        pair: 1,
        secs: 723.0,
    });
    for (w, h) in [(116, 29), (80, 24)] {
        println!("{}", draw(&app, w, h).text());
        app.dialog = Some(Dialog::StopRec { yes: false });
        println!("{}", draw(&app, w, h).text());
        app.dialog = Some(Dialog::Close { yes: true });
        println!("{}", draw(&app, w, h).text());
        app.dialog = None;
    }
}
