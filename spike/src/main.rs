// Tsunagi patchbay: throwaway test program ("spike").
//
// It answers the open questions from the mockup on a real PipeWire graph:
// makes mixes, wires apps into them by name, keeps re-wiring new streams,
// reads levels, and quits cleanly. It is not the app.
//
// Usage:
//   tsunagi-spike [--mix NAME]... [--mic NAME]... [--route APP:MIX]...
//                 [--wait-for-route] [--meters] [--for SECS]
//
//   --mix NAME       make a mix tsunagi.NAME that apps see as an output
//   --mic NAME       make a mix tsunagi.NAME that apps see as a microphone
//   --route APP:MIX  wire every audio stream whose app or node name is APP into MIX
//                    (APP can also be a device's node.name, e.g. fake_mic)
//   --wait-for-route only wire a stream after the session manager has given it
//                    its normal route, so Tsunagi's link is never the first one
//   --meters         read levels from every mix and print them once a second
//   --for SECS       quit after SECS seconds (otherwise Ctrl+C)
//   --no-restore     ask WirePlumber not to save or restore the mixes' volume
//                    (sets state.restore-props / state.restore-target = false)

use pipewire as pw;
use pw::{properties::properties, spa, types::ObjectType};
use spa::pod::Pod;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
struct NodeInfo {
    name: String,
    app: String,
    class: String,
}

#[derive(Clone, Debug)]
struct PortInfo {
    node: u32,
    dir: String,
    channel: String,
    name: String,
}

#[derive(Clone, Debug)]
struct LinkInfo {
    out_node: u32,
    out_port: u32,
    in_node: u32,
    in_port: u32,
}

struct State {
    t0: Instant,
    nodes: HashMap<u32, NodeInfo>,
    ports: HashMap<u32, PortInfo>,
    links: HashMap<u32, LinkInfo>,
    routes: Vec<(String, String)>,
    wait_for_route: bool,
    made: HashSet<(u32, u32)>,
    link_proxies: Vec<pw::link::Link>,
    first_seen: HashMap<u32, Instant>,
}

fn log(st: &State, msg: &str) {
    let ms = st.t0.elapsed().as_millis();
    println!("[{:>7} ms] {}", ms, msg);
    let _ = std::io::stdout().flush();
}

fn mix_node_name(mix: &str) -> String {
    format!("tsunagi.{}", mix)
}

/// Make every link that the routes ask for and that doesn't exist yet.
fn wire(st: &mut State, core: &pw::core::Core) {
    let routes = st.routes.clone();
    for (app, mix) in routes {
        let mix_name = mix_node_name(&mix);
        let Some(mix_id) = st
            .nodes
            .iter()
            .find(|(_, n)| n.name == mix_name)
            .map(|(id, _)| *id)
        else {
            continue;
        };
        let mix_inputs: Vec<(u32, PortInfo)> = st
            .ports
            .iter()
            .filter(|(_, p)| p.node == mix_id && p.dir == "in")
            .map(|(id, p)| (*id, p.clone()))
            .collect();
        if mix_inputs.is_empty() {
            continue;
        }
        let sources: Vec<u32> = st
            .nodes
            .iter()
            .filter(|(id, n)| {
                **id != mix_id
                    && (n.app == app || n.name == app)
                    && (n.class == "Stream/Output/Audio"
                        || n.class.starts_with("Audio/Source"))
            })
            .map(|(id, _)| *id)
            .collect();
        for src in sources {
            // a stream's own route, made by the session manager (not by us)
            let has_own_route = st
                .links
                .values()
                .any(|l| l.out_node == src && !st.made.contains(&(l.out_port, l.in_port)));
            let is_stream = st.nodes[&src].class.starts_with("Stream/");
            if st.wait_for_route && is_stream && !has_own_route {
                continue;
            }
            let outs: Vec<(u32, PortInfo)> = st
                .ports
                .iter()
                .filter(|(_, p)| p.node == src && p.dir == "out" && !p.name.starts_with("monitor_"))
                .map(|(id, p)| (*id, p.clone()))
                .collect();
            for (op, opi) in &outs {
                for (ip, ipi) in &mix_inputs {
                    // same channel, or a mono source goes to both sides
                    let matches = opi.channel == ipi.channel || opi.channel == "MONO";
                    if !matches || st.made.contains(&(*op, *ip)) {
                        continue;
                    }
                    let res = core.create_object::<pw::link::Link>(
                        "link-factory",
                        &properties! {
                            "link.output.node" => src.to_string(),
                            "link.output.port" => op.to_string(),
                            "link.input.node" => mix_id.to_string(),
                            "link.input.port" => ip.to_string(),
                        },
                    );
                    match res {
                        Ok(l) => {
                            st.made.insert((*op, *ip));
                            st.link_proxies.push(l);
                            let waited = st
                                .first_seen
                                .get(op)
                                .map(|t| t.elapsed().as_millis())
                                .unwrap_or(0);
                            let msg = format!(
                                "LINK {} ({}:{}) -> {} ({}) [{} ms after the port appeared]",
                                st.nodes[&src].name, src, opi.channel, mix_name, ipi.channel, waited
                            );
                            log(st, &msg);
                        }
                        Err(e) => {
                            let msg = format!("link failed: {e}");
                            log(st, &msg);
                        }
                    }
                }
            }
        }
    }
}

fn format_params() -> Vec<u8> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(obj),
    )
    .unwrap()
    .0
    .into_inner()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mixes: Vec<(String, bool)> = vec![];
    let mut routes = vec![];
    let mut meters = false;
    let mut wait_for_route = false;
    let mut run_for: Option<u64> = None;
    let mut no_restore = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--mix" => { i += 1; mixes.push((args[i].clone(), false)); }
            "--mic" => { i += 1; mixes.push((args[i].clone(), true)); }
            "--route" => {
                i += 1;
                let (a, m) = args[i].split_once(':').expect("--route APP:MIX");
                routes.push((a.to_string(), m.to_string()));
            }
            "--meters" => meters = true,
            "--wait-for-route" => wait_for_route = true,
            "--no-restore" => no_restore = true,
            "--for" => { i += 1; run_for = Some(args[i].parse()?); }
            other => panic!("unknown argument {other}"),
        }
        i += 1;
    }

    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(Some(properties! {
        "application.name" => "Tsunagi patchbay (spike)",
    }))?;
    let registry = core.get_registry_rc()?;

    let st = Rc::new(RefCell::new(State {
        t0: Instant::now(),
        nodes: HashMap::new(),
        ports: HashMap::new(),
        links: HashMap::new(),
        routes,
        wait_for_route,
        made: HashSet::new(),
        link_proxies: vec![],
        first_seen: HashMap::new(),
    }));

    // Mixes: null-audio-sink nodes, made without object.linger so PipeWire
    // removes them when this client goes away.
    let mut mix_proxies = vec![];
    for (name, mic) in &mixes {
        let class = if *mic { "Audio/Source/Virtual" } else { "Audio/Sink" };
        let mut props = properties! {
                "factory.name" => "support.null-audio-sink",
                "node.name" => mix_node_name(name),
                "node.description" => name.clone(),
                "media.class" => class,
                "audio.position" => "[ FL FR ]",
                "monitor.channel-volumes" => "true",
                "tsunagi.made-by" => "tsunagi",
        };
        if no_restore {
            props.insert("state.restore-props", "false");
            props.insert("state.restore-target", "false");
        }
        let node = core.create_object::<pw::node::Node>("adapter", &props)?;
        mix_proxies.push(node);
        log(&st.borrow(), &format!("MIX made tsunagi.{name} as {class}"));
    }

    let core_w = core.clone();
    let st_g = st.clone();
    let st_r = st.clone();
    let _reg = registry
        .add_listener_local()
        .global(move |g| {
            let Some(props) = g.props else { return };
            let mut s = st_g.borrow_mut();
            match g.type_ {
                ObjectType::Node => {
                    let n = NodeInfo {
                        name: props.get("node.name").unwrap_or("").to_string(),
                        app: props.get("application.name").unwrap_or("").to_string(),
                        class: props.get("media.class").unwrap_or("").to_string(),
                    };
                    if n.class.contains("Audio") {
                        let msg = format!("node + {} [{}] app={:?} class={}", g.id, n.name, n.app, n.class);
                        log(&s, &msg);
                    }
                    s.nodes.insert(g.id, n);
                }
                ObjectType::Port => {
                    let p = PortInfo {
                        node: props.get("node.id").and_then(|v| v.parse().ok()).unwrap_or(0),
                        dir: props.get("port.direction").unwrap_or("").to_string(),
                        channel: props.get("audio.channel").unwrap_or("").to_string(),
                        name: props.get("port.name").unwrap_or("").to_string(),
                    };
                    s.first_seen.insert(g.id, Instant::now());
                    s.ports.insert(g.id, p);
                }
                ObjectType::Link => {
                    let get = |k: &str| props.get(k).and_then(|v| v.parse().ok()).unwrap_or(0);
                    let l = LinkInfo {
                        out_node: get("link.output.node"),
                        out_port: get("link.output.port"),
                        in_node: get("link.input.node"),
                        in_port: get("link.input.port"),
                    };
                    let mine = s.made.contains(&(l.out_port, l.in_port));
                    let on = |id: u32| s.nodes.get(&id).map(|n| n.name.clone()).unwrap_or(id.to_string());
                    let msg = format!(
                        "link + {} {} -> {}{}",
                        g.id,
                        on(l.out_node),
                        on(l.in_node),
                        if mine { " (ours)" } else { "" }
                    );
                    log(&s, &msg);
                    s.links.insert(g.id, l);
                }
                _ => return,
            }
            wire(&mut s, &core_w);
        })
        .global_remove(move |id| {
            let mut s = st_r.borrow_mut();
            if let Some(l) = s.links.remove(&id) {
                let on = |id: u32| s.nodes.get(&id).map(|n| n.name.clone()).unwrap_or(id.to_string());
                let msg = format!("link - {} {} -> {}", id, on(l.out_node), on(l.in_node));
                log(&s, &msg);
                s.made.remove(&(l.out_port, l.in_port));
            }
            if let Some(n) = s.nodes.remove(&id) {
                if n.class.contains("Audio") {
                    let msg = format!("node - {} [{}]", id, n.name);
                    log(&s, &msg);
                }
            }
            if s.ports.remove(&id).is_some() {
                s.made.retain(|(o, i)| *o != id && *i != id);
            }
        })
        .register();

    // Level meters: one capture stream per mix that only reads peaks.
    let mut streams = vec![];
    let mut listeners = vec![];
    let peaks: Vec<(String, Arc<AtomicU32>)> = mixes
        .iter()
        .map(|(n, _)| (n.clone(), Arc::new(AtomicU32::new(0))))
        .collect();
    if meters {
        for ((name, mic), (_, peak)) in mixes.iter().zip(peaks.iter()) {
            let mut props = properties! {
                *pw::keys::MEDIA_TYPE => "Audio",
                *pw::keys::MEDIA_CATEGORY => "Monitor",
                *pw::keys::MEDIA_ROLE => "DSP",
                "target.object" => mix_node_name(name),
                "node.name" => format!("tsunagi.meter.{name}"),
                "node.passive" => "true",
                "node.dont-reconnect" => "true",
            };
            if !*mic {
                props.insert("stream.capture.sink", "true");
            }
            let stream = pw::stream::StreamRc::new(core.clone(), &format!("tsunagi meter {name}"), props)?;
            let peak = peak.clone();
            let l = stream
                .add_local_listener_with_user_data(())
                .process(move |s, _| {
                    if let Some(mut b) = s.dequeue_buffer() {
                        let d = &mut b.datas_mut()[0];
                        let n = d.chunk().size() as usize / 4;
                        if let Some(bytes) = d.data() {
                            let mut m = 0f32;
                            for k in 0..n {
                                let f = f32::from_le_bytes(bytes[k * 4..k * 4 + 4].try_into().unwrap());
                                m = m.max(f.abs());
                            }
                            let old = f32::from_bits(peak.load(Ordering::Relaxed));
                            if m > old {
                                peak.store(m.to_bits(), Ordering::Relaxed);
                            }
                        }
                    }
                })
                .register()?;
            let bytes = format_params();
            let mut params = [Pod::from_bytes(&bytes).unwrap()];
            stream.connect(
                spa::utils::Direction::Input,
                None,
                pw::stream::StreamFlags::AUTOCONNECT
                    | pw::stream::StreamFlags::MAP_BUFFERS
                    | pw::stream::StreamFlags::RT_PROCESS,
                &mut params,
            )?;
            streams.push(stream);
            listeners.push(l);
        }
    }

    let st_t = st.clone();
    let ml = mainloop.clone();
    let started = Instant::now();
    let peaks_t = peaks.clone();
    let timer = mainloop.loop_().add_timer(move |_| {
        if meters {
            let line: Vec<String> = peaks_t
                .iter()
                .map(|(n, p)| {
                    let v = f32::from_bits(p.swap(0, Ordering::Relaxed));
                    format!("{n} {:.1} dB", 20.0 * (v.max(1e-6)).log10())
                })
                .collect();
            log(&st_t.borrow(), &format!("METER {}", line.join(" | ")));
        }
        if let Some(secs) = run_for {
            if started.elapsed() >= Duration::from_secs(secs) {
                ml.quit();
            }
        }
    });
    timer.update_timer(Some(Duration::from_secs(1)), Some(Duration::from_secs(1)));

    let ml2 = mainloop.clone();
    let _sigint = mainloop.loop_().add_signal_local(pw::loop_::Signal::INT, move || ml2.quit());
    let ml3 = mainloop.clone();
    let _sigterm = mainloop.loop_().add_signal_local(pw::loop_::Signal::TERM, move || ml3.quit());

    mainloop.run();
    log(&st.borrow(), "QUIT (normal): disconnecting, PipeWire removes what we made");
    drop(streams);
    drop(mix_proxies);
    Ok(())
}
