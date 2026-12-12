//! The details view (`i`): PipeWire names, ports and the wires between them.

use super::*;

pub(super) struct PortRow {
    label: String,
    y: i32,
    /// Channels this port's sound goes to (sources) or comes from (outputs).
    chans: Vec<u8>,
    dim: bool,
}

pub(super) fn src_ports(g: &Graph, s: &Source) -> Vec<(String, Side)> {
    let nodes = source_nodes(g, s);
    if let Some(n) = nodes.first() {
        let ports = g.sound_outputs(n);
        if !ports.is_empty() {
            return ports
                .iter()
                .map(|p| (channel_word(&p.channel), g.port_side(n, p)))
                .collect();
        }
    }
    vec![("left".into(), Side::Left), ("right".into(), Side::Right)]
}

pub(super) fn out_ports(g: &Graph, o: &Listen) -> Vec<(String, Side)> {
    if let Some(n) = g.node_by_name(&o.output) {
        let ports = g.ports_of(n.id, Dir::In);
        if !ports.is_empty() {
            return ports
                .iter()
                .map(|p| {
                    let s = graph::side_of(&p.channel);
                    let s = if s == Side::Neither && ports.len() == 1 {
                        Side::Both
                    } else {
                        s
                    };
                    (channel_word(&p.channel), s)
                })
                .collect();
        }
    }
    vec![("left".into(), Side::Left), ("right".into(), Side::Right)]
}

pub(super) fn chans_for(side: Side, left: &[u8], right: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = match side {
        Side::Left => left.to_vec(),
        Side::Right => right.to_vec(),
        Side::Both => left.iter().chain(right.iter()).copied().collect(),
        Side::Neither => vec![],
    };
    v.sort();
    v.dedup();
    v
}

pub(super) fn details(c: &mut Canvas, app: &App, l: &Lay, m: &Mix) {
    let g = &app.snap.graph;
    let chans = m.channels() as i32;
    // Columns: port dots, channel dots, output dots.
    let pdot = l.sx + l.sw - 12;
    let cin = l.cx;
    let cout = cin + 11;
    let odot = l.mx + 4;
    let ss = sel(app, Focus::Sources);
    let ls = sel(app, Focus::Listen);
    let srows = app.source_rows();
    let sel_src = ss.and_then(|r| srows.get(r)).and_then(|r| r.item());

    // Sources and their ports.
    let mut y = l.top;
    let mut ports: Vec<PortRow> = vec![];
    if m.kind == MixKind::Output {
        c.put(l.sx + 6, y, "Apps sent here", K::Dim);
        y += 1;
        for (label, side) in [("front left", Side::Left), ("front right", Side::Right)] {
            c.put(l.sx + 2, y, label, K::Dim);
            c.put(pdot, y, "●", K::Dim);
            ports.push(PortRow {
                label: label.into(),
                y,
                chans: chans_for(side, &[1], &[2]),
                dim: true,
            });
            y += 1;
        }
        y += 1;
    }
    for (i, s) in m.sources.iter().enumerate() {
        if y + 2 > l.bottom - 6 {
            break;
        }
        if sel_src == Some(i) {
            c.bg(l.sx, y, pdot - l.sx - 1, Bg::Sel);
        }
        let k = src_cols(l, m);
        c.put(
            l.sx,
            y,
            if s.strip.on { "[on]" } else { "[off]" },
            if s.strip.on { K::On } else { K::Dim },
        );
        c.put_fit(l.sx + 6, y, &s.name, 9, K::Title);
        if let Some(t) = meter_text(app, &graph::source_meter_name(m, s.id), 5) {
            c.put(l.sx + 16, y, &t, K::Src((i % 4) as u8));
        }
        c.put(
            l.sx + 22,
            y,
            &if s.strip.mute {
                "mute".to_string()
            } else {
                format!("{:>3}%", s.strip.volume)
            },
            K::Plain,
        );
        let _ = k;
        let off = !s.strip.on || !m.on;
        if off {
            c.dim(l.sx, y, pdot - l.sx);
        }
        y += 1;
        for (label, side) in src_ports(g, s) {
            c.put_fit(l.sx + 2, y, &label, 22, K::Plain);
            c.put(pdot, y, "●", K::Plain);
            ports.push(PortRow {
                label,
                y,
                chans: chans_for(side, &s.strip.left, &s.strip.right),
                dim: off,
            });
            y += 1;
        }
        y += 1;
    }

    // Channel dots, a pair per group.
    let mut chan_y = vec![0i32; chans as usize + 1];
    let mut cy = l.top + 1;
    for p in 1..=m.pairs {
        let (a, b) = (p * 2 - 1, p * 2);
        c.put(cin + 3, cy, &a.to_string(), K::Ch(a));
        c.put(
            cin + 4 + a.to_string().len() as i32,
            cy,
            &b.to_string(),
            K::Ch(b),
        );
        for (j, ch) in [a, b].into_iter().enumerate() {
            let yy = cy + 1 + j as i32;
            chan_y[ch as usize] = yy;
            c.put(cin, yy, "●", K::Ch(ch));
            c.put(
                cin + 2,
                yy,
                &format!("{ch} {}", if j == 0 { "left" } else { "right" }),
                K::Plain,
            );
            c.put(cout, yy, "●", K::Ch(ch));
        }
        cy += 5;
    }

    // Outputs and their ports.
    let mut oy = l.top;
    let mut outs: Vec<PortRow> = vec![];
    for (i, o) in m.listen.iter().enumerate() {
        if ls.is_some_and(|r| app.listen_rows().get(r).and_then(|r| r.item()) == Some(i)) {
            c.bg(l.mx + 5, oy, l.mw - 4, Bg::Sel);
        }
        c.put(
            l.mx + 5,
            oy,
            if o.strip.on { "[on]" } else { "[off]" },
            if o.strip.on { K::On } else { K::Dim },
        );
        c.put_fit(l.mx + 11, oy, &o.name, l.mw - 16, K::Title);
        c.put(
            l.mx + l.mw - 4,
            oy,
            &format!("{:>3}%", o.strip.volume),
            K::Plain,
        );
        let off = !o.strip.on || !m.on;
        if off {
            c.dim(l.mx + 5, oy, l.mw - 4);
        }
        oy += 1;
        for (label, side) in out_ports(g, o) {
            c.put(odot, oy, "●", K::Plain);
            c.put_fit(odot + 2, oy, &label, l.mw - 7, K::Plain);
            outs.push(PortRow {
                label,
                y: oy,
                chans: chans_for(side, &o.strip.left, &o.strip.right),
                dim: off,
            });
            oy += 1;
        }
        oy += 1;
    }

    // Wires: each channel gets its own lane, so wires of one colour run together.
    let lanes_in = (cin - pdot - 2).max(1);
    let step_in = (lanes_in / chans.max(1)).clamp(1, 2);
    for p in &ports {
        for ch in &p.chans {
            if (*ch as i32) > chans {
                continue;
            }
            let lane = pdot + 2 + (*ch as i32 - 1) * step_in;
            c.wire(
                pdot + 1,
                p.y,
                lane.min(cin - 2),
                cin - 1,
                chan_y[*ch as usize],
                K::Ch(*ch),
                p.dim,
            );
        }
    }
    let lanes_out = (odot - cout - 2).max(1);
    let step_out = (lanes_out / chans.max(1)).clamp(1, 2);
    for o in &outs {
        for ch in &o.chans {
            if (*ch as i32) > chans {
                continue;
            }
            let lane = cout + 2 + (*ch as i32 - 1) * step_out;
            c.wire(
                cout + 1,
                chan_y[*ch as usize],
                lane.min(odot - 2),
                odot - 1,
                o.y,
                K::Ch(*ch),
                o.dim,
            );
        }
    }
    let _ = (
        &outs.first().map(|o| &o.label),
        &ports.first().map(|p| &p.label),
    );

    // PipeWire names, for people who want to find things in other tools.
    let mut ty = y.max(cy).max(oy) + 1;
    if ty + 2 <= l.bottom {
        c.put(l.sx + 2, ty, "pipewire names", K::Head);
        ty += 1;
        let mut rows = vec![(m.name.clone(), m.node_name())];
        for s in &m.sources {
            rows.push((s.name.clone(), s.match_name.clone()));
        }
        for o in &m.listen {
            rows.push((o.name.clone(), o.output.clone()));
        }
        for (a, b) in rows {
            if ty > l.bottom {
                break;
            }
            c.put_fit(l.sx + 2, ty, &a, 16, K::Plain);
            c.put_fit(l.sx + 19, ty, &b, l.w - l.sx - 22, K::Dim);
            ty += 1;
        }
    }
}

// ----- footer and dialogs --------------------------------------------------
