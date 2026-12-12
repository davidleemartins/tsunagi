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
        Dialog::Help,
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
