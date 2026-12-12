//! Dialogs drawn over the screen: help, add, new mix, rename, the pair
//! list, and the two-button ones (close, delete, reset).

use super::*;

pub(super) fn center(l: &Lay, w: i32, h: i32) -> (i32, i32) {
    let w = w.min(l.w - 2);
    let x = ((l.w - w) / 2).max(1);
    let y = ((l.h - h) / 2).max(1);
    (x, y)
}

pub(super) fn buttons(c: &mut Canvas, x: i32, w: i32, y: i32, a: &str, b: &str, first: bool) {
    button_pair(c, x, w, y, a, b, Some(first));
}

/// Two buttons; `pick` says which is lit (None: the cursor is elsewhere).
pub(super) fn button_pair(
    c: &mut Canvas,
    x: i32,
    w: i32,
    y: i32,
    a: &str,
    b: &str,
    pick: Option<bool>,
) {
    let a = format!("[ {a} ]");
    let b = format!("[ {b} ]");
    let total = (a.chars().count() + b.chars().count() + 5) as i32;
    let bx = x + (w - total) / 2;
    c.put(bx, y, &a, K::Title);
    let b_x = bx + a.chars().count() as i32 + 5;
    c.put(b_x, y, &b, K::Title);
    match pick {
        Some(true) => c.sel(bx, y, a.chars().count() as i32),
        Some(false) => c.sel(b_x, y, b.chars().count() as i32),
        None => {}
    }
}

pub(super) fn text_box(
    c: &mut Canvas,
    l: &Lay,
    title: &str,
    w: i32,
    lines: &[(&str, K)],
    btn: Option<(&str, &str, bool)>,
) {
    let h = lines.len() as i32 + 4 + if btn.is_some() { 2 } else { 0 };
    let (x, y) = center(l, w, h);
    let w = w.min(l.w - 2);
    c.dialog(x, y, w, h, title);
    for (j, (t, k)) in lines.iter().enumerate() {
        c.put_fit(x + 3, y + 2 + j as i32, t, w - 5, *k);
    }
    if let Some((a, b, first)) = btn {
        buttons(c, x, w, y + h - 3, a, b, first);
    }
}

pub(super) fn dialog(c: &mut Canvas, app: &App, l: &Lay, d: &Dialog) {
    let mix_name = app.current().map(|m| m.name.clone()).unwrap_or_default();
    match d {
        Dialog::Help { sel, edit } => {
            let left = [
                ("tab", "next column"),
                ("1-9", "channel: 3 is the pair 3 4"),
                ("⏎", "open a row, or list a pair"),
                ("→ ⏎", "on a name: pick channels"),
                ("x", "take it off"),
                ("a", "add a source or output"),
                ("c", "add a channel pair"),
                ("n", "new mix"),
                ("d", "delete a mix"),
                ("e", "rename a mix"),
                ("t", "separate tracks on or off"),
                ("r", "record, or stop recording"),
            ];
            let right = [
                ("- +", "volume"),
                ("shift - +", "volume by 1%"),
                ("m", "mute"),
                ("o", "on or off"),
                ("space", "mix on or off"),
                ("←→", "move a slider"),
                ("b", "balance to the middle"),
                ("i", "details on or off"),
                ("s", "output or mic, in i"),
                ("q", "close Tsunagi"),
                ("R", "reset everything"),
                ("", ""),
            ];
            let w = 76;
            // Settings first, then the keys: two lines per key when there's
            // room, one when there isn't.
            let sets = 5;
            let rows = left.len() as i32;
            let gap = if l.h >= rows * 2 + 6 + sets { 2 } else { 1 };
            let h = rows * gap - gap + 1 + sets + 5;
            let (x, y) = center(l, w, h);
            let w = w.min(l.w - 2);
            c.dialog(x, y, w, h, "Keys & settings");
            let set = &app.setup.settings;
            c.put(x + 3, y + 2, "SETTINGS", K::Head);
            let fmt = format!("WAV, {}", set.record_format.name());
            let others: Vec<&str> = crate::setup::RecordFormat::ALL
                .iter()
                .filter(|f| **f != set.record_format)
                .map(|f| f.name())
                .collect();
            let fmt_note = format!("or {}, or {}", others[0], others[1]);
            let folder = match edit {
                Some(t) => format!("{t}▏"),
                None => set.folder_text().to_string(),
            };
            let folder_note = if edit.is_some() {
                "⏎ keeps it, esc doesn't"
            } else {
                "⏎ changes it"
            };
            let lines: [(&str, &str, bool, &str); 3] = [
                (
                    "Highlight",
                    set.highlight.name(),
                    true,
                    set.highlight.note(),
                ),
                ("Record folder", &folder, false, folder_note),
                ("Record format", &fmt, true, &fmt_note),
            ];
            for (j, (label, val, arrows, note)) in lines.iter().enumerate() {
                let yy = y + 3 + j as i32;
                if *sel == j {
                    c.sel(x + 2, yy, w - 4);
                }
                c.put(x + 3, yy, label, K::Plain);
                let vw = if j == 1 { w - 23 - 24 } else { 18 };
                if *arrows {
                    c.put(x + 18, yy, "◂", K::Key);
                    let n = c.put_fit(x + 20, yy, val, vw, K::Title);
                    c.put(x + 21 + n, yy, "▸", K::Key);
                } else {
                    // A long folder shows its end, where the name is.
                    let n = val.chars().count() as i32;
                    let shown: String = if n > vw {
                        let skip = (n - vw + 1) as usize;
                        format!("…{}", val.chars().skip(skip).collect::<String>())
                    } else {
                        val.to_string()
                    };
                    c.put(x + 20, yy, &shown, K::Title);
                }
                let nx = (x + 20 + vw + 2).max(x + 44);
                c.put_fit(nx, yy, note, x + w - 2 - nx, K::Dim);
            }
            let ky = y + 2 + sets;
            c.put(x + 3, ky, "KEYS", K::Head);
            for (j, ((ka, da), (kb, db))) in left.iter().zip(right.iter()).enumerate() {
                let yy = ky + 1 + j as i32 * gap;
                if yy >= y + h - 2 {
                    break;
                }
                c.put(x + 3, yy, ka, K::Key);
                c.put_fit(x + 13, yy, da, 27, K::Plain);
                if w > 50 {
                    c.put(x + 42, yy, kb, K::Key);
                    c.put_fit(x + 53, yy, db, w - 55, K::Plain);
                }
            }
            c.put_fit(
                x + 3,
                y + h - 2,
                "↑↓ move   ←→ changes a setting   esc closes",
                w - 5,
                K::Dim,
            );
        }
        Dialog::Record { sel, yes } => {
            if let Some(m) = app.current() {
                record_box(c, app, l, m, *sel, *yes);
            }
        }
        Dialog::StopRec { yes } => {
            let w = 66;
            let mut lines = app.stop_lines(w as usize - 8);
            lines.push(String::new());
            lines.push("←→ picks a button, ⏎ presses it. y stops, esc keeps going.".into());
            let last = lines.len() - 1;
            let lines: Vec<(&str, K)> = lines
                .iter()
                .enumerate()
                .map(|(j, t)| {
                    let k = if j == 0 { K::Plain } else { K::Dim };
                    let k = if j == last { K::Dim } else { k };
                    (t.as_str(), k)
                })
                .collect();
            text_box(
                c,
                l,
                "Stop recording?",
                w,
                &lines,
                Some(("Stop", "Keep going", *yes)),
            );
        }
        Dialog::Close { yes } if app.rec.is_some() => {
            let lines = [
                ("Closing stops the recording and keeps the files,", K::Plain),
                ("and removes your mixes and wires.", K::Plain),
                ("They'll be back next time you open this.", K::Plain),
                ("", K::Plain),
                (
                    "←→ picks a button, ⏎ presses it. y closes, esc stays.",
                    K::Dim,
                ),
            ];
            text_box(
                c,
                l,
                "Close Tsunagi?",
                60,
                &lines,
                Some(("Close", "Stay", *yes)),
            );
        }
        Dialog::Close { yes } => {
            let n = app.setup.mixes.iter().filter(|m| m.on).count();
            let first = if n == 0 {
                "Nothing is live, so closing changes nothing.".to_string()
            } else {
                format!(
                    "Closing removes your {} and wires.",
                    plural(n, "live mix", "live mixes")
                )
            };
            let lines = [
                (first.as_str(), K::Plain),
                ("They'll be back next time you open this.", K::Plain),
                ("", K::Plain),
                (
                    "←→ picks a button, ⏎ presses it. y closes, esc stays.",
                    K::Dim,
                ),
            ];
            text_box(
                c,
                l,
                "Close Tsunagi?",
                60,
                &lines,
                Some(("Close", "Stay", *yes)),
            );
        }
        Dialog::Reset { yes } => {
            let n = app.setup.mixes.len();
            let mixes = if n == 1 {
                "  your mix and all its wires".to_string()
            } else {
                format!("  your {n} mixes and all their wires")
            };
            let lines = [
                ("This removes:", K::Plain),
                (mixes.as_str(), K::Plain),
                ("  your saved setup, so nothing comes back", K::Plain),
                ("  next time you open Tsunagi", K::Plain),
                ("", K::Plain),
                (
                    "Not touched: your speakers, mics and other devices,",
                    K::Dim,
                ),
                ("other apps' settings, and PipeWire's own config.", K::Dim),
                ("", K::Plain),
                (
                    "←→ picks a button, ⏎ presses it. y resets, esc cancels.",
                    K::Plain,
                ),
            ];
            text_box(
                c,
                l,
                "Reset everything?",
                62,
                &lines,
                Some(("Reset everything", "Cancel", *yes)),
            );
        }
        Dialog::DeleteMix { yes } => {
            let lines = [
                ("This removes the mix and its wires, and takes it", K::Plain),
                ("out of your saved setup.", K::Plain),
                ("", K::Plain),
                (
                    "←→ picks a button, ⏎ presses it. y deletes, esc keeps it.",
                    K::Plain,
                ),
            ];
            text_box(
                c,
                l,
                &format!("Delete {mix_name}?"),
                64,
                &lines,
                Some(("Delete", "Keep", *yes)),
            );
        }
        Dialog::Pair { pair, sel } => {
            let (a, b) = (pair * 2 - 1, pair * 2);
            let Some(m) = app.current() else { return };
            let tick = |inn: &[u8], right: &[u8]| {
                let l = inn.contains(&a);
                let r = right.contains(&b);
                let any = inn.iter().chain(right).any(|c| *c == a || *c == b);
                if l && r {
                    "[x]"
                } else if any {
                    "[-]"
                } else {
                    "[ ]"
                }
            };
            let mut lines: Vec<(String, String, K, bool)> = vec![];
            lines.push(("GOES INTO IT".into(), String::new(), K::Head, false));
            if m.sources.is_empty() {
                lines.push(("  no sources yet".into(), String::new(), K::Dim, false));
            }
            for (j, s) in m.sources.iter().enumerate() {
                lines.push((
                    format!("{} {}", tick(&s.strip.left, &s.strip.right), s.name),
                    if s.strip.on {
                        String::new()
                    } else {
                        "off".into()
                    },
                    K::Plain,
                    j == *sel,
                ));
            }
            lines.push((String::new(), String::new(), K::Plain, false));
            lines.push(("HEARD ON".into(), String::new(), K::Head, false));
            if m.listen.is_empty() {
                lines.push(("  no outputs yet".into(), String::new(), K::Dim, false));
            }
            for (j, o) in m.listen.iter().enumerate() {
                lines.push((
                    format!("{} {}", tick(&o.strip.left, &o.strip.right), o.name),
                    if o.strip.on {
                        String::new()
                    } else {
                        "off".into()
                    },
                    K::Plain,
                    m.sources.len() + j == *sel,
                ));
            }
            pick_box(
                c,
                l,
                &format!("Channels {a} {b}"),
                &lines,
                &[
                    "[-] means only one side uses it.",
                    "space ticks or unticks, esc closes.",
                ],
            );
        }
        Dialog::Rename { name } => {
            let field = format!(
                "Name   [ {name}▏{} ]",
                " ".repeat(30usize.saturating_sub(name.chars().count()))
            );
            let lines = [
                (field.as_str(), K::Plain),
                ("", K::Plain),
                ("⏎ saves, esc cancels.", K::Dim),
            ];
            text_box(c, l, &format!("Rename {mix_name}"), 52, &lines, None);
        }
        Dialog::NewMix {
            name,
            mic,
            devices,
            row,
        } => {
            let w = 64;
            let h = 22;
            let (x, y) = center(l, w, h);
            let w = w.min(l.w - 2);
            c.dialog(x, y, w, h, "New mix");
            let field = format!(
                "[ {name}{}{} ]",
                if *row == 0 { "▏" } else { " " },
                " ".repeat(34usize.saturating_sub(name.chars().count()))
            );
            c.put(x + 3, y + 2, "Name", K::Plain);
            c.put_fit(x + 16, y + 2, &field, w - 18, K::Plain);
            if *row == 0 {
                c.sel(x + 2, y + 2, w - 4);
            }
            let yours = match (app.your_device(*mic), *mic) {
                (Some(n), true) => format!("your mic, {}, goes into it", n.label()),
                (Some(n), false) => format!("your speakers, {}, hear it", n.label()),
                (None, true) => "your mic goes into it (none found right now)".into(),
                (None, false) => "your speakers hear it (none found right now)".into(),
            };
            c.put(x + 3, y + 4, "Apps see it as", K::Head);
            radio(
                c,
                x,
                y + 5,
                w,
                (!*mic, *row == 1),
                "an output",
                "apps play into it, the way they play into speakers",
            );
            radio(
                c,
                x,
                y + 7,
                w,
                (*mic, *row == 2),
                "a mic",
                "calls and recorders pick it as their mic",
            );
            c.put(x + 3, y + 10, "Start with", K::Head);
            radio(
                c,
                x,
                y + 11,
                w,
                (!*devices, *row == 3),
                "nothing",
                "an empty mix",
            );
            radio(
                c,
                x,
                y + 13,
                w,
                (*devices, *row == 4),
                "your devices",
                &yours,
            );
            c.put_fit(
                x + 3,
                y + 16,
                "You can change all of this after.",
                w - 5,
                K::Dim,
            );
            c.put_fit(
                x + 3,
                y + 17,
                "↑↓ move   space picks   ⏎ creates   esc cancels",
                w - 5,
                K::Dim,
            );
            buttons(c, x, w, y + 19, "Create", "Cancel", true);
        }
        Dialog::SwitchKind { yes } => {
            let Some(m) = app.current() else { return };
            let to_mic = m.kind == MixKind::Output;
            let first = if to_mic {
                format!("Calls and recorders will see {} as a mic.", m.name)
            } else {
                format!("Apps will see {} as an output.", m.name)
            };
            let users = app.mix_users(m);
            let using = if users.is_empty() {
                "No app is using it right now.".to_string()
            } else {
                let verb = if to_mic {
                    "playing into"
                } else {
                    "recording from"
                };
                format!(
                    "{} {} {verb} it now.",
                    join_names(&users),
                    if users.len() == 1 { "is" } else { "are" }
                )
            };
            let action = if to_mic {
                "Make it a mic"
            } else {
                "Make it an output"
            };
            let lines = [
                (first.as_str(), K::Plain),
                ("", K::Plain),
                (
                    "Tsunagi removes the mix and makes it again, so any",
                    K::Plain,
                ),
                (
                    "app using it now loses it until you pick it again",
                    K::Plain,
                ),
                ("in that app.", K::Plain),
                ("", K::Plain),
                (using.as_str(), K::Plain),
                ("", K::Plain),
                ("Its sources, pairs and Listen on stay as they are.", K::Dim),
                ("", K::Plain),
                (
                    "←→ picks a button, ⏎ presses it. y switches, esc cancels.",
                    K::Plain,
                ),
            ];
            text_box(
                c,
                l,
                &format!(
                    "Make {} {}?",
                    m.name,
                    if to_mic { "a mic" } else { "an output" }
                ),
                64,
                &lines,
                Some((action, "Cancel", *yes)),
            );
        }
        Dialog::Route {
            src,
            item,
            sel,
            sides,
            ..
        } => {
            let Some(m) = app.current() else { return };
            let (name, strip) = if *src {
                let Some(s) = m.sources.get(*item) else {
                    return;
                };
                (&s.name, &s.strip)
            } else {
                let Some(o) = m.listen.get(*item) else { return };
                (&o.name, &o.strip)
            };
            let verb = if *src { "goes to" } else { "hears" };
            let mut lines: Vec<(String, String, K, bool)> = vec![];
            let mut pick = 0;
            for line in route_lines(m.pairs, *sides) {
                let here = line.pickable() && pick == *sel;
                if line.pickable() {
                    pick += 1;
                }
                let tick = |on: bool| if on { "[✓]" } else { "[ ]" };
                lines.push(match line {
                    RouteLine::Head(0) => ("CHANNEL PAIRS".into(), String::new(), K::Head, false),
                    RouteLine::Head(h) => (
                        format!(
                            "{} {}",
                            if h == 1 { "LEFT" } else { "RIGHT" },
                            verb.to_uppercase()
                        ),
                        String::new(),
                        K::Head,
                        false,
                    ),
                    RouteLine::Blank => (String::new(), String::new(), K::Plain, false),
                    RouteLine::Pair(p) => {
                        let on = strip.pairs().contains(&p);
                        (
                            format!("{} {} {}", tick(on), p * 2 - 1, p * 2),
                            pair_note(m, *src, *item, p, on),
                            K::Plain,
                            here,
                        )
                    }
                    RouteLine::Side(right, ch) => {
                        let side = if right { &strip.right } else { &strip.left };
                        (
                            format!("{} {ch}", tick(side.contains(&ch))),
                            String::new(),
                            K::Plain,
                            here,
                        )
                    }
                    RouteLine::AddPair => (
                        "+ add a pair".into(),
                        format!("makes {} {}", m.pairs * 2 + 1, m.pairs * 2 + 2),
                        K::Plain,
                        here,
                    ),
                    RouteLine::Switch => (
                        if *sides {
                            "Back to pairs".into()
                        } else {
                            "Left and right on their own…".into()
                        },
                        String::new(),
                        K::Plain,
                        here,
                    ),
                });
            }
            pick_box(
                c,
                l,
                &format!("{name} {verb}"),
                &lines,
                &["space ticks, ⏎ is done, esc puts it back."],
            );
        }
        Dialog::AddSource { apps, devices, sel } => {
            let mut lines: Vec<(String, String, K, bool)> = vec![];
            lines.push(("APPS PLAYING NOW".into(), String::new(), K::Head, false));
            if apps.is_empty() {
                lines.push((
                    "  nothing is playing right now".into(),
                    String::new(),
                    K::Dim,
                    false,
                ));
            }
            for (j, a) in apps.iter().enumerate() {
                lines.push((a.label.clone(), a.what.clone(), K::Plain, j == *sel));
            }
            lines.push((String::new(), String::new(), K::Plain, false));
            lines.push(("DEVICES AND MIXES".into(), String::new(), K::Head, false));
            if devices.is_empty() {
                lines.push(("  none".into(), String::new(), K::Dim, false));
            }
            for (j, d) in devices.iter().enumerate() {
                lines.push((
                    d.label.clone(),
                    d.what.clone(),
                    K::Plain,
                    apps.len() + j == *sel,
                ));
            }
            pick_box(
                c,
                l,
                &format!("Add to {mix_name}"),
                &lines,
                &[
                    "It goes to 1 2. You can pick its channels after.",
                    "⏎ adds, esc cancels.",
                ],
            );
        }
        Dialog::AddOutput { outputs, sel } => {
            let mut lines: Vec<(String, String, K, bool)> =
                vec![("OUTPUTS".into(), String::new(), K::Head, false)];
            if outputs.is_empty() {
                lines.push(("  none to add".into(), String::new(), K::Dim, false));
            }
            for (j, o) in outputs.iter().enumerate() {
                lines.push((o.label.clone(), o.what.clone(), K::Plain, j == *sel));
            }
            pick_box(
                c,
                l,
                &format!("Hear {mix_name} on"),
                &lines,
                &[
                    "It hears 1 2. You can pick its channels after.",
                    "⏎ adds, esc cancels.",
                ],
            );
        }
    }
}

/// A choice in the New mix dialog: (picked, cursor on it).
fn radio(c: &mut Canvas, x: i32, y: i32, w: i32, (on, cursor): (bool, bool), t: &str, d: &str) {
    c.put(
        x + 3,
        y,
        if on { "(•)" } else { "( )" },
        if on { K::Key } else { K::Dim },
    );
    c.put(x + 7, y, t, if on { K::Title } else { K::Plain });
    c.put_fit(x + 7, y + 1, d, w - 9, K::Dim);
    if cursor {
        c.sel(x + 2, y, w - 4);
    }
}

/// "Firefox", "Firefox and Music", "Firefox, Music and Chrome".
fn join_names(v: &[String]) -> String {
    match v {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Who else is on a pair, for the channel list. For a source: the other
/// sources on it. For an output: what goes into it.
fn pair_note(m: &Mix, src: bool, item: usize, pair: u8, on: bool) -> String {
    let names: Vec<&str> = m
        .sources
        .iter()
        .enumerate()
        .filter(|(j, s)| !(src && *j == item) && s.strip.on)
        .filter(|(_, s)| feeds_pair(s.strip.left.iter().chain(&s.strip.right), pair))
        .map(|(_, s)| s.name.as_str())
        .collect();
    match (names.is_empty(), src, on) {
        (true, true, true) => "only this".into(),
        (true, _, _) => "nothing yet".into(),
        (false, true, _) => format!("also {}", names.join(", ")),
        (false, false, _) => names.join(", "),
    }
}

pub(super) fn pick_box(
    c: &mut Canvas,
    l: &Lay,
    title: &str,
    lines: &[(String, String, K, bool)],
    foot: &[&str],
) {
    let w = 56;
    let room = (l.h - 8 - foot.len() as i32 - 2).max(4) as usize;
    // Keep the selected line in view when the list is long.
    let selpos = lines.iter().position(|x| x.3).unwrap_or(0);
    let start = if lines.len() > room {
        selpos.saturating_sub(room - 1).min(lines.len() - room)
    } else {
        0
    };
    let shown = &lines[start..lines.len().min(start + room)];
    let h = shown.len() as i32 + foot.len() as i32 + 5;
    let (x, y) = center(l, w, h);
    let w = w.min(l.w - 2);
    c.dialog(x, y, w, h, title);
    // Notes sit at the right. When one is too long for that, they start
    // right after the longest label that has one instead.
    let note_max = shown
        .iter()
        .map(|(_, b, ..)| b.chars().count())
        .max()
        .unwrap_or(0);
    let longest = shown
        .iter()
        .filter(|(a, b, k, _)| *k == K::Plain && !a.is_empty() && !b.is_empty())
        .map(|(a, ..)| a.chars().count() as i32)
        .max()
        .unwrap_or(0);
    let nx = if note_max <= 14 {
        x + w - 16
    } else {
        (x + 5 + longest + 4).min(x + w - 16)
    };
    for (j, (a, b, k, on)) in shown.iter().enumerate() {
        let yy = y + 2 + j as i32;
        if *k == K::Plain && !a.is_empty() {
            c.put(x + 3, yy, if *on { "▸" } else { " " }, K::Key);
            let aw = if b.is_empty() { w - 8 } else { nx - x - 7 };
            c.put_fit(x + 5, yy, a, aw, if *on { K::Title } else { K::Plain });
            c.put_fit(nx, yy, b, x + w - 2 - nx, K::Dim);
            if *on {
                c.sel(x + 2, yy, w - 4);
            }
        } else {
            c.put_fit(x + 3, yy, a, w - 5, *k);
        }
    }
    for (j, f) in foot.iter().enumerate() {
        c.put_fit(
            x + 3,
            y + h - 1 - foot.len() as i32 + j as i32 - 1,
            f,
            w - 5,
            K::Dim,
        );
    }
}

/// The box before recording: one file per pair, the ticks, where it goes,
/// how much room is left, and warnings that never stop you.
fn record_box(c: &mut Canvas, app: &App, l: &Lay, m: &Mix, sel: usize, yes: bool) {
    let v = crate::ui::rec::view(app, m);
    let w = 76;
    // Fit the window: warnings go first, then (only on a tiny window) rows.
    let fixed = 15;
    let room = l.h - 2 - fixed;
    let rows = (v.rows.len() as i32).min(room.max(1));
    let spare = room - rows;
    let nwarn = if v.warnings.is_empty() || spare < 2 {
        0
    } else {
        (v.warnings.len() as i32).min(spare - 1)
    };
    let h = fixed + rows + if nwarn > 0 { nwarn + 1 } else { 0 };
    let (x, y) = center(l, w, h);
    let w = w.min(l.w - 2);
    c.dialog(x, y, w, h, &format!("Record {}", m.name));
    let mut yy = y + 2;
    c.put(x + 3, yy, "FILES, ONE PER PAIR", K::Head);
    c.put_fit(
        x + 31,
        yy,
        &format!("each starts with {}", v.stamp),
        w - 33,
        K::Dim,
    );
    yy += 1;
    for r in v.rows.iter().take(rows as usize) {
        let (a, b) = (r.pair * 2 - 1, r.pair * 2);
        let n = c.put(x + 3, yy, &a.to_string(), K::Ch(a));
        c.put(x + 4 + n, yy, &b.to_string(), K::Ch(b));
        c.put_fit(x + 8, yy, &r.what, 22, K::Title);
        c.put_fit(x + 31, yy, &r.file, w - 31 - 10, K::Dim);
        let (note, k) = if r.silent {
            ("silent", K::Bad)
        } else if r.mono && app.rec_mono {
            ("mono", K::Dim)
        } else {
            ("", K::Dim)
        };
        c.put(x + w - 9, yy, note, k);
        yy += 1;
    }
    yy += 1;
    let tick = |c: &mut Canvas, yy: i32, on: bool, t: &str, here: bool| {
        c.put(
            x + 3,
            yy,
            if on { "[✓]" } else { "[ ]" },
            if on { K::Key } else { K::Dim },
        );
        c.put_fit(x + 7, yy, t, w - 10, K::Plain);
        if here {
            c.sel(x + 2, yy, w - 4);
        }
    };
    tick(c, yy, app.rec_mono, "Mono files for mono pairs", sel == 0);
    tick(
        c,
        yy + 1,
        app.rec_mixed,
        &format!("Also one mixed file: {}", v.mixed_file),
        sel == 1,
    );
    yy += 3;
    // Where it goes, and where to change that when there's room.
    let saves = format!("Saves to {} as WAV, {}", v.folder_text, v.format);
    let hint = "change it in ? settings";
    let inner = w - 5;
    let (sn, hn) = (saves.chars().count() as i32, hint.chars().count() as i32);
    c.put_fit(x + 3, yy, &saves, inner, K::Plain);
    if sn + 2 + hn <= inner {
        c.put(x + 3 + inner - hn, yy, hint, K::Dim);
    }
    match &v.space {
        Some((t, true)) => {
            c.put_fit(x + 3, yy + 1, &format!("⚠ {t}"), w - 5, K::Bad);
        }
        Some((t, false)) => {
            c.put_fit(x + 3, yy + 1, t, w - 5, K::Plain);
        }
        None => {
            c.put_fit(
                x + 3,
                yy + 1,
                "Couldn't tell how much room is left",
                w - 5,
                K::Dim,
            );
        }
    }
    yy += 3;
    let cut = v.warnings.len() as i32 > nwarn;
    for (j, t) in v.warnings.iter().take(nwarn as usize).enumerate() {
        let t = if cut && j as i32 == nwarn - 1 {
            format!(
                "⚠ {} more warnings: make the window taller to see them",
                v.warnings.len() - j
            )
        } else {
            format!("⚠ {t}")
        };
        c.put_fit(x + 3, yy, &t, w - 5, K::Bad);
        yy += 1;
    }
    if nwarn > 0 {
        yy += 1;
    }
    c.put_fit(
        x + 3,
        yy,
        "↑↓ move   space ticks   ⏎ starts   esc closes",
        w - 5,
        K::Dim,
    );
    let pick = (sel == 2).then_some(yes);
    button_pair(c, x, w, yy + 2, "Start recording", "Cancel", pick);
}
