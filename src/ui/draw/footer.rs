//! The key hints at the bottom, which follow the selected row.

use super::*;

pub(super) fn footer(c: &mut Canvas, app: &App, l: &Lay) {
    let y = l.h - 3;
    let main = if app.status.0.starts_with('⚠') {
        K::Bad
    } else {
        K::Plain
    };
    let n = c.put_fit(2, y, &app.status.0, l.w - 4, main);
    // The second half shows only when all of it fits.
    let room = l.w - 7 - n;
    let rest = app.status.1.chars().count() as i32;
    if rest > 0 && room >= rest {
        c.put_fit(2 + n + 3, y, &app.status.1, room, K::Dim);
    }
    if let Err(e) = &app.saved {
        c.put_fit(
            2,
            y,
            &format!("Couldn't save your setup: {e}"),
            l.w - 4,
            K::Bad,
        );
    }
    let mut keys = footer_keys(app, l.wide);
    // The last one or two (? and q) always stay; drop row keys from the
    // end until everything fits.
    let keep = if l.wide { 2 } else { 1 };
    let need = |(k, d): &(&str, &str)| (k.chars().count() + d.chars().count() + 4) as i32;
    while keys.len() > keep && 2 + keys.iter().map(need).sum::<i32>() > l.w - 2 {
        keys.remove(keys.len() - keep - 1);
    }
    let mut x = 2;
    for kd in &keys {
        if x + need(kd) > l.w - 2 {
            break;
        }
        let (k, d) = kd;
        x += c.put(x, l.h - 2, k, K::Key);
        x += c.put(x, l.h - 2, &format!(" {d}   "), K::Dim);
    }
}

/// The keys at the bottom: the ones that work on the row you're on, most
/// useful first. Narrow windows show fewer and shorter ones.
pub(super) fn footer_keys(app: &App, wide: bool) -> Vec<(&'static str, &'static str)> {
    let row = match app.focus {
        Focus::Sources => app.selected_source_row(),
        Focus::Listen => app.selected_listen_row(),
        _ => None,
    };
    let on_chan = app.on_chan();
    let item = |add: &'static str| -> Vec<(&'static str, &'static str)> {
        match row {
            Some(Row::Item(_)) if on_chan => vec![
                ("⏎", "pick channels"),
                ("←", "back to the name"),
                ("→", "next column"),
            ],
            Some(Row::Item(i)) => vec![
                ("⏎", "open"),
                if app.focus == Focus::Listen && app.open_listen == Some(i) {
                    ("→", "next column")
                } else {
                    ("→", "channels")
                },
                ("- +", "volume"),
                ("m", "mute"),
                ("o", "on or off"),
                ("x", "remove"),
            ],
            Some(Row::Level(_)) => vec![
                ("←→", "volume"),
                ("shift ←→", "by 1%"),
                ("- +", "volume"),
                ("m", "mute"),
                ("o", "on or off"),
                ("esc", "close"),
            ],
            Some(Row::Balance(_)) => vec![
                ("←→", "balance"),
                ("shift ←→", "by 1%"),
                ("b", "middle"),
                ("esc", "close"),
            ],
            Some(Row::Side(..)) => vec![
                ("1-9", "channel on or off for this side"),
                ("x", "clear this side"),
                ("esc", "close"),
            ],
            Some(Row::Record) if app.rec.is_some() => {
                vec![("r", "stop recording"), ("tab", "next column")]
            }
            Some(Row::Record) => vec![
                ("⏎", "record settings"),
                ("r", "start recording"),
                ("tab", "next column"),
            ],
            Some(Row::Add) | None => vec![("⏎", add), ("tab", "next column")],
        }
    };
    let mut v: Vec<(&'static str, &'static str)> = if app.details && wide {
        vec![
            ("s", "output or mic"),
            ("⏎", "open"),
            ("a", "add"),
            ("t", "separate tracks"),
            ("i", "simple view"),
        ]
    } else {
        match app.focus {
            Focus::Mixes => {
                if app.row(Focus::Mixes) >= app.setup.mixes.len() {
                    vec![("⏎", "new mix"), ("tab", "next column")]
                } else {
                    vec![
                        ("tab", "next column"),
                        ("space", "mix on or off"),
                        ("n", "new mix"),
                        ("d", "delete"),
                        ("e", "rename"),
                    ]
                }
            }
            Focus::Channels => {
                let on_pair = app
                    .current()
                    .is_some_and(|m| app.row(Focus::Channels) < m.pairs as usize);
                if on_pair {
                    vec![
                        ("⏎", "what's in it"),
                        ("c", "add pair"),
                        ("x", "remove last pair"),
                        ("- +", "mix volume"),
                    ]
                } else {
                    vec![("⏎", "add pair"), ("- +", "mix volume")]
                }
            }
            Focus::Sources => item("add source"),
            Focus::Listen => item("add output"),
        }
    };
    if wide {
        v.push(("?", "keys & settings"));
        v.push(("q", "close"));
    } else {
        // Short words so the important keys still fit.
        for k in v.iter_mut() {
            k.1 = match k.1 {
                "what's in it" => "list",
                "channel on or off for this side" => "channel",
                "back to the name" => "name",
                "mix on or off" => "on/off",
                "on or off" => "on/off",
                "next column" => "next",
                "remove last pair" => "remove last",
                "by 1%" => "1%",
                d => d,
            };
            if *k == ("- +", "volume") {
                *k = ("-+", "vol");
            } else if *k == ("- +", "mix volume") {
                *k = ("-+", "mix vol");
            }
        }
        v.push(("?", "help"));
    }
    v
}
