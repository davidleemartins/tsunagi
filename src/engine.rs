//! The PipeWire side of Tsunagi.
//!
//! Everything PipeWire happens on one thread of its own. The screen sends it
//! the whole setup whenever something changes, and it makes the graph match:
//! mixes, the small loopbacks that carry each source at its own volume,
//! level meters, and links. It sends back a copy of the graph and the levels.
//!
//! Nothing is made with `object.linger`, so when Tsunagi quits (or crashes)
//! PipeWire removes everything it made.

use crate::changes;
use crate::graph::{Dir, Graph, Link, Node, Port};
use crate::record;
use crate::setup::{NODE_PREFIX, Setup};
use pipewire as pw;
use pw::{properties::properties, spa, types::ObjectType};
use spa::pod::{Pod, Value, ValueArray};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::CString;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// What other programs see as our name.
pub const APP_NAME: &str = "Tsunagi patchbay";

/// Requests from the screen to the PipeWire thread.
pub enum Cmd {
    /// Make the graph match this setup.
    Apply(Setup),
    /// Move a default output or mic that points at a Tsunagi mix back to a
    /// real device. Answered with [`Event::DefaultsFixed`].
    FixDefaults,
    /// Start recording a mix. Answered with [`Event::Recording`], then
    /// [`Event::Rec`] news.
    Record { mix_id: String, plan: record::Plan },
    /// Stop recording; the files are finished and [`record::News::Done`] comes.
    StopRecord,
    /// Remove everything we made and stop.
    Quit,
}

/// News from the PipeWire thread.
pub enum Event {
    /// The first look at the graph is done.
    Ready { other_instance: bool },
    /// The graph changed.
    Graph(Snapshot),
    /// Peak level per meter name, 0.0 to 1.0 (can go above 1.0 when loud).
    Levels(HashMap<String, f32>),
    /// Something went wrong that the user may want to know about.
    Problem(String),
    /// Answer to [`Cmd::FixDefaults`]: what was moved, in plain words.
    DefaultsFixed(Vec<String>),
    /// Answer to [`Cmd::Record`]: started, or why not.
    Recording(Result<(), String>),
    /// News from the recording.
    Rec(record::News),
    /// The thread has stopped (after Quit, or because PipeWire went away).
    Stopped,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub graph: Graph,
    /// Links Tsunagi made, as (output port, input port).
    pub ours: BTreeSet<(u32, u32)>,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Only link a stream after WirePlumber has given it its normal route.
    pub wait_for_route: bool,
}

pub struct Engine {
    tx: pw::channel::Sender<Cmd>,
    pub events: mpsc::Receiver<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Engine {
    /// Connects to PipeWire on a new thread. Fails if PipeWire isn't running.
    pub fn start(opts: Options) -> anyhow::Result<Engine> {
        let (tx, rx) = pw::channel::channel::<Cmd>();
        let (ev_tx, ev_rx) = mpsc::channel();
        let (ok_tx, ok_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("pipewire".into())
            .spawn(move || {
                if let Err(e) = run(opts, rx, ev_tx.clone(), ok_tx.clone()) {
                    let _ = ok_tx.send(Err(e.to_string()));
                    let _ = ev_tx.send(Event::Problem(e.to_string()));
                }
                let _ = ev_tx.send(Event::Stopped);
            })?;
        match ok_rx.recv() {
            Ok(Ok(())) => Ok(Engine {
                tx,
                events: ev_rx,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                anyhow::bail!("couldn't connect to PipeWire: {e}")
            }
            Err(_) => {
                let _ = thread.join();
                anyhow::bail!("couldn't connect to PipeWire")
            }
        }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    /// Waits for the next event, up to `timeout`.
    pub fn wait(&self, timeout: Duration) -> Option<Event> {
        self.events.recv_timeout(timeout).ok()
    }

    /// Removes everything we made and waits for the thread to end.
    pub fn stop(mut self) {
        self.send(Cmd::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = self.tx.send(Cmd::Quit);
            let _ = t.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Inside the PipeWire thread

/// A node we bound so we can set its volume. If something else (like
/// WirePlumber restoring an old volume) changes it, we set ours again.
struct Knob {
    _node: Rc<pw::node::Node>,
    _listener: pw::node::NodeListener,
    want: Rc<Cell<Want>>,
    apply: Rc<dyn Fn()>,
}

/// Left and right volume (linear) and mute. Channels take turns: odd
/// channels get the left volume, even ones the right.
use crate::changes::Want;

fn channel_volumes(v: [f32; 2], channels: usize) -> Vec<f32> {
    (0..channels).map(|i| v[i % 2]).collect()
}

impl Knob {
    fn new(node: pw::node::Node, channels: usize, want: Want) -> Knob {
        let node = Rc::new(node);
        let want = Rc::new(Cell::new(want));
        let last_fix = Rc::new(Cell::new(Instant::now() - Duration::from_secs(10)));
        let fixes = Rc::new(Cell::new(0u32));
        let apply: Rc<dyn Fn()> = {
            let node = node.clone();
            let want = want.clone();
            Rc::new(move || {
                let (v, m) = want.get();
                let bytes = props_pod(&channel_volumes(v, channels), m);
                if let Some(pod) = Pod::from_bytes(&bytes) {
                    node.set_param(spa::param::ParamType::Props, 0, pod);
                }
            })
        };
        let listener = {
            let want = want.clone();
            let apply = apply.clone();
            node.add_listener_local()
                .param(move |_seq, id, _index, _next, param| {
                    if id != spa::param::ParamType::Props {
                        return;
                    }
                    let Some(param) = param else { return };
                    let Some((vols, mute)) = read_props(param) else {
                        return;
                    };
                    let (v, m) = want.get();
                    let off = vols
                        .iter()
                        .enumerate()
                        .any(|(i, x)| (x - v[i % 2]).abs() > 0.001)
                        || mute.is_some_and(|x| x != m);
                    if off {
                        // Don't fight forever if something keeps changing it.
                        if last_fix.get().elapsed() > Duration::from_secs(2) {
                            fixes.set(0);
                        }
                        if fixes.get() < 5 {
                            fixes.set(fixes.get() + 1);
                            last_fix.set(Instant::now());
                            apply();
                        }
                    }
                })
                .register()
        };
        node.subscribe_params(&[spa::param::ParamType::Props]);
        let k = Knob {
            _node: node,
            _listener: listener,
            want,
            apply,
        };
        (k.apply)();
        k
    }

    fn set(&self, want: Want) {
        if self.want.get() != want {
            self.want.set(want);
            (self.apply)();
        }
    }
}

/// A Props pod with channel volumes and mute.
fn props_pod(vols: &[f32], mute: bool) -> Vec<u8> {
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamProps.as_raw(),
        id: spa::param::ParamType::Props.as_raw(),
        properties: vec![
            spa::pod::Property {
                key: spa::sys::SPA_PROP_channelVolumes,
                flags: spa::pod::PropertyFlags::empty(),
                value: Value::ValueArray(ValueArray::Float(vols.to_vec())),
            },
            spa::pod::Property {
                key: spa::sys::SPA_PROP_mute,
                flags: spa::pod::PropertyFlags::empty(),
                value: Value::Bool(mute),
            },
        ],
    };
    spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &Value::Object(obj),
    )
    .map(|(c, _)| c.into_inner())
    .unwrap_or_default()
}

/// Reads channel volumes and mute out of a Props pod.
fn read_props(pod: &Pod) -> Option<(Vec<f32>, Option<bool>)> {
    let (_, v) =
        spa::pod::deserialize::PodDeserializer::deserialize_any_from(pod.as_bytes()).ok()?;
    let Value::Object(obj) = v else { return None };
    let mut vols = None;
    let mut mute = None;
    for p in obj.properties {
        if p.key == spa::sys::SPA_PROP_channelVolumes {
            if let Value::ValueArray(ValueArray::Float(v)) = p.value {
                vols = Some(v);
            }
        } else if p.key == spa::sys::SPA_PROP_mute
            && let Value::Bool(b) = p.value
        {
            mute = Some(b);
        }
    }
    Some((vols?, mute))
}

/// The format meters ask for: 32-bit float, stereo.
fn meter_format() -> Vec<u8> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    info.set_channels(2);
    let mut pos = [0u32; spa::param::audio::MAX_CHANNELS];
    pos[0] = spa::sys::SPA_AUDIO_CHANNEL_FL;
    pos[1] = spa::sys::SPA_AUDIO_CHANNEL_FR;
    info.set_position(pos);
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &Value::Object(obj),
    )
    .map(|(c, _)| c.into_inner())
    .unwrap_or_default()
}

struct MixObj {
    shape: changes::MixShape,
    _proxy: pw::node::Node,
    knob: Option<(u32, Knob)>,
}

struct LoopObj {
    module: *mut pw::sys::pw_impl_module,
    knob: Option<(u32, Knob)>,
}

struct MeterObj {
    _stream: pw::stream::StreamRc,
    _listener: pw::stream::StreamListener<()>,
    peak: Arc<AtomicU32>,
}

/// A recording in progress: the capture stream and the writer thread.
struct RecObj {
    mix_id: String,
    stream: Option<(pw::stream::StreamRc, pw::stream::StreamListener<()>)>,
    shared: Arc<record::Shared>,
    writer: Option<std::thread::JoinHandle<()>>,
}

impl RecObj {
    /// Stops taking sound, lets the writer finish the files, and waits
    /// for it when `wait` (on quit, so nothing is cut short).
    fn stop(&mut self, wait: bool) {
        self.stream = None;
        self.shared.stop.store(true, Ordering::Release);
        if wait && let Some(t) = self.writer.take() {
            let _ = t.join();
        }
    }
}

struct St {
    opts: Options,
    rec: Option<RecObj>,
    our_pid: u32,
    setup: Setup,
    graph: Graph,
    /// client id -> (pid, application.name)
    clients: HashMap<u32, (u32, String)>,
    mixes: HashMap<String, MixObj>,
    loops: HashMap<String, LoopObj>,
    meters: HashMap<String, MeterObj>,
    links: HashMap<(u32, u32), pw::link::Link>,
    failed: HashMap<(u32, u32), Instant>,
    metadata: Option<(pw::metadata::Metadata, pw::metadata::MetadataListener)>,
    synced: bool,
    dirty: bool,
    changed: bool,
    want_defaults_fixed: Option<Vec<String>>,
    /// Writers still finishing their files after a stop.
    finishing: Vec<std::thread::JoinHandle<()>>,
}

fn run(
    opts: Options,
    rx: pw::channel::Receiver<Cmd>,
    ev: mpsc::Sender<Event>,
    ok: mpsc::Sender<Result<(), String>>,
) -> anyhow::Result<()> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(Some(properties! {
        "application.name" => APP_NAME,
        "application.id" => "tsunagi",
    }))?;
    let registry = core.get_registry_rc()?;
    let _ = ok.send(Ok(()));

    let st = Rc::new(RefCell::new(St {
        opts,
        rec: None,
        our_pid: std::process::id(),
        setup: Setup::default(),
        graph: Graph::default(),
        clients: HashMap::new(),
        mixes: HashMap::new(),
        loops: HashMap::new(),
        meters: HashMap::new(),
        links: HashMap::new(),
        failed: HashMap::new(),
        metadata: None,
        synced: false,
        dirty: true,
        changed: true,
        want_defaults_fixed: None,
        finishing: vec![],
    }));

    // Registry: keep our copy of the graph up to date.
    let _reg = {
        let st_g = st.clone();
        let st_r = st.clone();
        let reg_w = registry.downgrade();
        registry
            .add_listener_local()
            .global(move |g| {
                let Some(props) = g.props else { return };
                let mut s = st_g.borrow_mut();
                let get = |k: &str| props.get(k).unwrap_or("").to_string();
                let num = |k: &str| props.get(k).and_then(|v| v.parse::<u32>().ok());
                match g.type_ {
                    ObjectType::Client => {
                        let pid = num("pipewire.sec.pid")
                            .or_else(|| num("application.process.id"))
                            .unwrap_or(0);
                        s.clients.insert(g.id, (pid, get("application.name")));
                    }
                    ObjectType::Node => {
                        let n = Node {
                            id: g.id,
                            name: get("node.name"),
                            app: get("application.name"),
                            class: get("media.class"),
                            description: get("node.description"),
                            media_name: get("media.name"),
                            client: num("client.id"),
                            ours: false,
                            tsunagi: props.get("tsunagi.made-by") == Some("tsunagi"),
                            priority: props
                                .get("priority.session")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0),
                        };
                        s.graph.nodes.insert(g.id, n);
                    }
                    ObjectType::Port => {
                        let dir = if props.get("port.direction") == Some("in") {
                            Dir::In
                        } else {
                            Dir::Out
                        };
                        let p = Port {
                            id: g.id,
                            node: num("node.id").unwrap_or(0),
                            dir,
                            channel: get("audio.channel"),
                            name: get("port.name"),
                            index: num("port.id").unwrap_or(0),
                            monitor: props.get("port.monitor") == Some("true"),
                        };
                        s.graph.ports.insert(g.id, p);
                    }
                    ObjectType::Link => {
                        let l = Link {
                            id: g.id,
                            out_node: num("link.output.node").unwrap_or(0),
                            out_port: num("link.output.port").unwrap_or(0),
                            in_node: num("link.input.node").unwrap_or(0),
                            in_port: num("link.input.port").unwrap_or(0),
                            client: num("client.id"),
                        };
                        s.graph.links.insert(g.id, l);
                    }
                    ObjectType::Metadata => {
                        if props.get("metadata.name") == Some("default")
                            && s.metadata.is_none()
                            && let Some(reg) = reg_w.upgrade()
                            && let Ok(md) = reg.bind::<pw::metadata::Metadata, _>(g)
                        {
                            let st_m = st_g.clone();
                            let l = md
                                .add_listener_local()
                                .property(move |subject, key, _type, value| {
                                    if subject != 0 {
                                        return 0;
                                    }
                                    let name = value.and_then(json_name);
                                    let Ok(mut s) = st_m.try_borrow_mut() else {
                                        return 0;
                                    };
                                    match key {
                                        Some("default.audio.sink") => s.graph.default_sink = name,
                                        Some("default.audio.source") => {
                                            s.graph.default_source = name
                                        }
                                        Some("default.configured.audio.sink") => {
                                            s.graph.configured_sink = name
                                        }
                                        Some("default.configured.audio.source") => {
                                            s.graph.configured_source = name
                                        }
                                        None => {
                                            s.graph.default_sink = None;
                                            s.graph.default_source = None;
                                            s.graph.configured_sink = None;
                                            s.graph.configured_source = None;
                                        }
                                        _ => return 0,
                                    }
                                    s.changed = true;
                                    0
                                })
                                .register();
                            s.metadata = Some((md, l));
                        }
                        return;
                    }
                    _ => return,
                }
                s.dirty = true;
                s.changed = true;
            })
            .global_remove(move |id| {
                let mut s = st_r.borrow_mut();
                s.clients.remove(&id);
                let mut hit = s.graph.nodes.remove(&id).is_some();
                if s.graph.ports.remove(&id).is_some() {
                    hit = true;
                    // Links to a port that's gone are gone too.
                    s.links.retain(|(o, i), _| *o != id && *i != id);
                    s.failed.retain(|(o, i), _| *o != id && *i != id);
                }
                if let Some(l) = s.graph.links.remove(&id) {
                    hit = true;
                    // If someone removed one of our links, forget the proxy
                    // so we can make it again.
                    s.links.remove(&(l.out_port, l.in_port));
                }
                for m in s.mixes.values_mut() {
                    if m.knob.as_ref().is_some_and(|(k, _)| *k == id) {
                        m.knob = None;
                    }
                }
                for l in s.loops.values_mut() {
                    if l.knob.as_ref().is_some_and(|(k, _)| *k == id) {
                        l.knob = None;
                    }
                }
                if hit {
                    s.dirty = true;
                    s.changed = true;
                }
            })
            .register()
    };

    // First round trip: after it, we've seen the whole graph.
    let first_sync = core.sync(0)?;
    let pending_sync: Rc<Cell<Option<pw::spa::utils::result::AsyncSeq>>> = Rc::new(Cell::new(None));
    let _core_l = {
        let st_d = st.clone();
        let ev_d = ev.clone();
        let ev_e = ev.clone();
        let ml = mainloop.downgrade();
        let pending = pending_sync.clone();
        let core_w = core.downgrade();
        let second_sync: Cell<Option<pw::spa::utils::result::AsyncSeq>> = Cell::new(None);
        core.add_listener_local()
            .done(move |id, seq| {
                if id != pw::core::PW_ID_CORE {
                    return;
                }
                // The first round trip shows every object; objects we bound
                // in it (the default devices) answer by the second.
                if seq == first_sync {
                    if let Some(c) = core_w.upgrade() {
                        second_sync.set(c.sync(2).ok());
                    }
                    return;
                }
                let mut s = st_d.borrow_mut();
                if second_sync.get().is_some_and(|x| x == seq) && !s.synced {
                    s.synced = true;
                    let me = s.our_pid;
                    let other = s
                        .clients
                        .values()
                        .any(|(pid, app)| *pid != me && app == APP_NAME);
                    let _ = ev_d.send(Event::Ready {
                        other_instance: other,
                    });
                }
                if pending.get().is_some_and(|p| p == seq) {
                    pending.set(None);
                    if let Some(msgs) = s.want_defaults_fixed.take() {
                        let _ = ev_d.send(Event::DefaultsFixed(msgs));
                    }
                }
            })
            .error(move |id, _seq, res, msg| {
                if id == pw::core::PW_ID_CORE && res == -libc::EPIPE {
                    let _ = ev_e.send(Event::Problem("PipeWire went away".into()));
                    if let Some(ml) = ml.upgrade() {
                        ml.quit();
                    }
                } else if id == pw::core::PW_ID_CORE && res != -libc::ENOENT {
                    // ENOENT is "unknown resource": we let go of something
                    // PipeWire had already removed, which is harmless.
                    let _ = ev_e.send(Event::Problem(format!("PipeWire: {msg}")));
                }
            })
            .register()
    };

    // Commands from the screen.
    let _rx = {
        let st_c = st.clone();
        let ml = mainloop.downgrade();
        let core_c = core.clone();
        let pending = pending_sync.clone();
        let ev_c = ev.clone();
        rx.attach(mainloop.loop_(), move |cmd| match cmd {
            Cmd::Apply(setup) => {
                let mut s = st_c.borrow_mut();
                s.setup = setup;
                s.dirty = true;
            }
            Cmd::FixDefaults => {
                let mut s = st_c.borrow_mut();
                let msgs = fix_defaults(&s);
                s.want_defaults_fixed = Some(msgs);
                if let Ok(seq) = core_c.sync(1) {
                    pending.set(Some(seq));
                }
            }
            Cmd::Record { mix_id, plan } => {
                let mut s = st_c.borrow_mut();
                let res = start_recording(&mut s, &core_c, &ev_c, mix_id, plan);
                let _ = ev_c.send(Event::Recording(res));
                s.dirty = true;
            }
            Cmd::StopRecord => {
                let mut s = st_c.borrow_mut();
                if let Some(mut r) = s.rec.take() {
                    r.stop(false);
                    // The writer finishes on its own; keep the handle so a
                    // quit right after still waits for it.
                    s.finishing.extend(r.writer.take());
                }
                s.dirty = true;
            }
            Cmd::Quit => {
                cleanup(&mut st_c.borrow_mut());
                if let Some(ml) = ml.upgrade() {
                    ml.quit();
                }
            }
        })
    };

    // A short tick: make the graph match the setup, send news to the screen.
    let tick = {
        let st_t = st.clone();
        let core_t = core.clone();
        let ctx = context.clone();
        let reg_t = registry.clone();
        let ev_t = ev.clone();
        let last_levels = Cell::new(Instant::now());
        mainloop.loop_().add_timer(move |_| {
            let mut s = st_t.borrow_mut();
            if s.synced && s.dirty {
                s.dirty = false;
                reconcile(&mut s, &core_t, &ctx, &reg_t, &ev_t);
            }
            if s.changed {
                s.changed = false;
                mark_ours(&mut s);
                let snap = Snapshot {
                    graph: s.graph.clone(),
                    ours: s.links.keys().copied().collect(),
                };
                let _ = ev_t.send(Event::Graph(snap));
            }
            if last_levels.get().elapsed() >= Duration::from_millis(50) {
                last_levels.set(Instant::now());
                let levels: HashMap<String, f32> = s
                    .meters
                    .iter()
                    .map(|(n, m)| (n.clone(), f32::from_bits(m.peak.swap(0, Ordering::Relaxed))))
                    .collect();
                if !levels.is_empty() {
                    let _ = ev_t.send(Event::Levels(levels));
                }
            }
        })
    };
    tick.update_timer(
        Some(Duration::from_millis(20)),
        Some(Duration::from_millis(20)),
    );

    mainloop.run();
    cleanup(&mut st.borrow_mut());
    Ok(())
}

/// `{"name":"alsa_output.foo"}` -> `alsa_output.foo`
fn json_name(v: &str) -> Option<String> {
    let i = v.find("\"name\"")?;
    let rest = &v[i + 6..];
    let rest = &rest[rest.find(':')? + 1..];
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn mark_ours(s: &mut St) {
    let me = s.our_pid;
    let ours: HashSet<u32> = s
        .clients
        .iter()
        .filter(|(_, (pid, _))| *pid == me)
        .map(|(id, _)| *id)
        .collect();
    for n in s.graph.nodes.values_mut() {
        n.ours = n.client.is_some_and(|c| ours.contains(&c));
    }
}

/// What the engine holds right now, for working out what to change.
fn have(s: &St) -> changes::Have {
    changes::Have {
        mixes: s.mixes.iter().map(|(k, m)| (k.clone(), m.shape)).collect(),
        loops: s.loops.keys().cloned().collect(),
        meters: s.meters.keys().cloned().collect(),
        recording: s
            .rec
            .iter()
            .filter(|r| r.stream.is_some())
            .map(|r| r.mix_id.clone())
            .collect(),
        links: s.links.keys().copied().collect(),
        failed: s
            .failed
            .iter()
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(3))
            .map(|(k, _)| *k)
            .collect(),
    }
}

/// Makes PipeWire match the setup: works out the changes (see
/// `changes.rs`), then makes and drops nodes, loopbacks, meters and links.
fn reconcile(
    s: &mut St,
    core: &pw::core::CoreRc,
    ctx: &pw::context::ContextRc,
    reg: &pw::registry::RegistryRc,
    ev: &mpsc::Sender<Event>,
) {
    mark_ours(s);
    let c = changes::changes(&s.setup, &s.graph, &have(s), s.opts.wait_for_route);

    // Mixes.
    for id in &c.drop_mixes {
        s.mixes.remove(id);
    }
    for m in &c.make_mixes {
        let props = properties! {
            "factory.name" => "support.null-audio-sink",
            "node.name" => m.node_name.clone(),
            "node.description" => m.description.clone(),
            "media.class" => m.media_class,
            "audio.position" => m.positions.clone(),
            "monitor.channel-volumes" => "true",
            "tsunagi.made-by" => "tsunagi",
        };
        match core.create_object::<pw::node::Node>("adapter", &props) {
            Ok(proxy) => {
                s.mixes.insert(
                    m.id.clone(),
                    MixObj {
                        shape: m.shape,
                        _proxy: proxy,
                        knob: None,
                    },
                );
            }
            Err(e) => {
                let _ = ev.send(Event::Problem(format!(
                    "couldn't make the mix {}: {e}",
                    m.description
                )));
            }
        }
    }
    for v in &c.mix_volumes {
        let node = s
            .graph
            .node_by_name(&v.node_name)
            .filter(|n| n.ours)
            .cloned();
        if let Some(m) = s.mixes.get_mut(&v.id) {
            m.knob = set_knob(reg, m.knob.take(), node, v.channels as usize, v.want);
        }
    }

    // Loopbacks, one per source and per output that hears the mix.
    for name in &c.drop_loops {
        if let Some(l) = s.loops.remove(name) {
            drop(l.knob);
            unsafe { pw::sys::pw_impl_module_destroy(l.module) };
        }
    }
    for name in &c.make_loops {
        match load_loopback(ctx, name) {
            Some(module) => {
                s.loops.insert(name.clone(), LoopObj { module, knob: None });
            }
            None => {
                let _ = ev.send(Event::Problem(format!(
                    "couldn't load a loopback for {name}"
                )));
            }
        }
    }
    for spec in &c.loop_volumes {
        let out_name = format!("{}.out", spec.name);
        let node = s.graph.node_by_name(&out_name).filter(|n| n.ours).cloned();
        if let Some(l) = s.loops.get_mut(&spec.name) {
            l.knob = set_knob(reg, l.knob.take(), node, 2, (spec.volume, spec.mute));
        }
    }

    // Meters.
    for name in &c.drop_meters {
        s.meters.remove(name);
    }
    for name in &c.make_meters {
        match make_meter(core, name) {
            Ok(m) => {
                s.meters.insert(name.clone(), m);
            }
            Err(e) => {
                let _ = ev.send(Event::Problem(format!("couldn't make a level meter: {e}")));
            }
        }
    }

    // Links.
    for k in &c.drop_links {
        s.links.remove(k);
        // Dropping the proxy removes a link we made; make sure anyway.
        if let Some(l) = s
            .graph
            .links
            .values()
            .find(|l| (l.out_port, l.in_port) == *k)
        {
            reg.destroy_global(l.id);
        }
    }
    for k in &c.make_links {
        let (Some(op), Some(ip)) = (s.graph.ports.get(&k.0), s.graph.ports.get(&k.1)) else {
            continue;
        };
        let props = properties! {
            "link.output.node" => op.node.to_string(),
            "link.output.port" => k.0.to_string(),
            "link.input.node" => ip.node.to_string(),
            "link.input.port" => k.1.to_string(),
            "tsunagi.made-by" => "tsunagi",
        };
        match core.create_object::<pw::link::Link>("link-factory", &props) {
            Ok(l) => {
                s.links.insert(*k, l);
            }
            Err(_) => {
                s.failed.insert(*k, Instant::now());
            }
        }
    }
}

/// Sets the volume on a node we hold, or binds the node first if it's new
/// (or came back with a new id). With no node yet, nothing to set.
fn set_knob(
    reg: &pw::registry::RegistryRc,
    knob: Option<(u32, Knob)>,
    node: Option<Node>,
    channels: usize,
    want: Want,
) -> Option<(u32, Knob)> {
    match (knob, node) {
        (Some((id, k)), Some(n)) if id == n.id => {
            k.set(want);
            Some((id, k))
        }
        (_, Some(n)) => bind_node(reg, &n).map(|node| (n.id, Knob::new(node, channels, want))),
        (k, None) => k,
    }
}

fn bind_node(reg: &pw::registry::RegistryRc, n: &Node) -> Option<pw::node::Node> {
    // The registry needs a GlobalObject to bind; build a minimal one.
    let obj = pw::registry::GlobalObject {
        id: n.id,
        permissions: pw::permissions::PermissionFlags::all(),
        type_: ObjectType::Node,
        version: 3,
        props: None::<&spa::utils::dict::DictRef>,
    };
    reg.bind::<pw::node::Node, _>(&obj).ok()
}

fn load_loopback(ctx: &pw::context::ContextRc, name: &str) -> Option<*mut pw::sys::pw_impl_module> {
    let common = "node.autoconnect = false node.dont-reconnect = true tsunagi.made-by = tsunagi \
                  state.restore-props = false state.restore-target = false";
    let args = format!(
        "{{ audio.position = [ FL FR ] node.description = \"Tsunagi {name}\" \
         capture.props = {{ node.name = \"{name}.in\" media.name = \"{name}.in\" {common} }} \
         playback.props = {{ node.name = \"{name}.out\" media.name = \"{name}.out\" {common} }} }}"
    );
    let module = CString::new("libpipewire-module-loopback").ok()?;
    let args = CString::new(args).ok()?;
    let m = unsafe {
        pw::sys::pw_context_load_module(
            ctx.as_raw_ptr(),
            module.as_ptr(),
            args.as_ptr(),
            std::ptr::null_mut(),
        )
    };
    if m.is_null() { None } else { Some(m) }
}

fn make_meter(core: &pw::core::CoreRc, name: &str) -> anyhow::Result<MeterObj> {
    let props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        "node.name" => name.to_string(),
        "media.name" => name.to_string(),
        "node.autoconnect" => "false",
        "node.passive" => "true",
        "node.dont-reconnect" => "true",
        "tsunagi.made-by" => "tsunagi",
        "state.restore-props" => "false",
    };
    let stream = pw::stream::StreamRc::new(core.clone(), name, props)?;
    let peak = Arc::new(AtomicU32::new(0));
    let p = peak.clone();
    let listener = stream
        .add_local_listener_with_user_data(())
        .process(move |s, _| {
            if let Some(mut b) = s.dequeue_buffer() {
                let d = &mut b.datas_mut()[0];
                let n = d.chunk().size() as usize / 4;
                if let Some(bytes) = d.data() {
                    let mut m = 0f32;
                    for k in 0..n.min(bytes.len() / 4) {
                        let f = f32::from_le_bytes([
                            bytes[k * 4],
                            bytes[k * 4 + 1],
                            bytes[k * 4 + 2],
                            bytes[k * 4 + 3],
                        ]);
                        m = m.max(f.abs());
                    }
                    let old = f32::from_bits(p.load(Ordering::Relaxed));
                    if m > old {
                        p.store(m.to_bits(), Ordering::Relaxed);
                    }
                }
            }
        })
        .register()?;
    let bytes = meter_format();
    let pod = Pod::from_bytes(&bytes).ok_or_else(|| anyhow::anyhow!("bad meter format"))?;
    let mut params = [pod];
    stream.connect(
        spa::utils::Direction::Input,
        None,
        pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
        &mut params,
    )?;
    Ok(MeterObj {
        _stream: stream,
        _listener: listener,
        peak,
    })
}

/// The format the recorder asks for: 32-bit float, one channel per mix
/// channel, named AUX0, AUX1 and so on so nothing gets mixed or moved.
fn record_format(channels: u32) -> Vec<u8> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    info.set_channels(channels);
    let mut pos = [0u32; spa::param::audio::MAX_CHANNELS];
    for (i, p) in pos.iter_mut().take(channels as usize).enumerate() {
        *p = spa::sys::SPA_AUDIO_CHANNEL_AUX0 + i as u32;
    }
    info.set_position(pos);
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &Value::Object(obj),
    )
    .map(|(c, _)| c.into_inner())
    .unwrap_or_default()
}

/// Makes the capture stream for a mix and starts the writer. The stream's
/// real-time callback does nothing but copy samples into the ring.
fn start_recording(
    s: &mut St,
    core: &pw::core::CoreRc,
    ev: &mpsc::Sender<Event>,
    mix_id: String,
    plan: record::Plan,
) -> Result<(), String> {
    if s.rec.is_some() {
        return Err("already recording".into());
    }
    let Some(mix) = s.setup.mixes.iter().find(|m| m.id == mix_id && m.on) else {
        return Err("that mix isn't on".into());
    };
    let name = crate::graph::rec_name(mix);
    let channels = plan.channels as u32;
    let shared = record::Shared::new(plan.channels);
    let ev_w = ev.clone();
    let writer = record::start(plan, shared.clone(), move |n| {
        let _ = ev_w.send(Event::Rec(n));
    })?;
    let mut rec = RecObj {
        mix_id,
        stream: None,
        shared: shared.clone(),
        writer: Some(writer),
    };
    let made = (|| -> anyhow::Result<_> {
        let props = properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            "node.name" => name.clone(),
            "media.name" => name.clone(),
            "node.autoconnect" => "false",
            "node.dont-reconnect" => "true",
            "tsunagi.made-by" => "tsunagi",
            "state.restore-props" => "false",
        };
        let stream = pw::stream::StreamRc::new(core.clone(), &name, props)?;
        let ring = shared.clone();
        let rate = shared.clone();
        let listener = stream
            .add_local_listener_with_user_data(())
            .param_changed(move |_, _, id, param| {
                let Some(param) = param else { return };
                if id != spa::param::ParamType::Format.as_raw() {
                    return;
                }
                let mut info = spa::param::audio::AudioInfoRaw::new();
                if info.parse(param).is_ok() && info.rate() > 0 {
                    rate.rate.store(info.rate(), Ordering::Release);
                }
            })
            .process(move |st, _| {
                if let Some(mut b) = st.dequeue_buffer() {
                    let d = &mut b.datas_mut()[0];
                    let off = d.chunk().offset() as usize;
                    let n = d.chunk().size() as usize;
                    if let Some(bytes) = d.data() {
                        let end = (off + n).min(bytes.len());
                        ring.ring.push_bytes(&bytes[off.min(end)..end]);
                    }
                }
            })
            .register()?;
        let bytes = record_format(channels);
        let pod = Pod::from_bytes(&bytes).ok_or_else(|| anyhow::anyhow!("bad format"))?;
        let mut params = [pod];
        stream.connect(
            spa::utils::Direction::Input,
            None,
            pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
            &mut params,
        )?;
        Ok((stream, listener))
    })();
    match made {
        Ok(st) => {
            rec.stream = Some(st);
            s.rec = Some(rec);
            Ok(())
        }
        Err(e) => {
            rec.stop(true);
            Err(format!("couldn't start recording: {e}"))
        }
    }
}

/// Removes everything we made: links, meters, loopbacks, mixes. A
/// recording is stopped and its files finished first.
fn cleanup(s: &mut St) {
    if let Some(mut r) = s.rec.take() {
        r.stop(true);
    }
    for t in s.finishing.drain(..) {
        let _ = t.join();
    }
    s.links.clear();
    s.meters.clear();
    for (_, l) in s.loops.drain() {
        drop(l.knob);
        unsafe { pw::sys::pw_impl_module_destroy(l.module) };
    }
    s.mixes.clear();
    s.setup = Setup::default();
}

/// Points a default output or mic that's a Tsunagi mix back at a real device.
fn fix_defaults(s: &St) -> Vec<String> {
    let mut msgs = vec![];
    let Some((md, _)) = &s.metadata else {
        msgs.push("couldn't read the default devices".into());
        return msgs;
    };
    let g = &s.graph;
    let checks = [
        (
            "default.configured.audio.sink",
            g.configured_sink.clone(),
            true,
            "output",
        ),
        (
            "default.configured.audio.source",
            g.configured_source.clone(),
            false,
            "mic",
        ),
    ];
    for (key, current, sink, what) in checks {
        let Some(cur) = current else { continue };
        if !cur.starts_with(NODE_PREFIX) {
            continue;
        }
        let best = g
            .nodes
            .values()
            .filter(|n| !n.name.starts_with(NODE_PREFIX) && !n.tsunagi)
            .filter(|n| {
                if sink {
                    n.class == "Audio/Sink"
                } else {
                    n.class == "Audio/Source" || n.class == "Audio/Source/Virtual"
                }
            })
            .max_by_key(|n| n.priority);
        match best {
            Some(n) => {
                let v = format!("{{ \"name\": \"{}\" }}", n.name);
                md.set_property(0, key, Some("Spa:String:JSON"), Some(&v));
                msgs.push(format!("Default {what} moved from {cur} to {}", n.label()));
            }
            None => {
                md.set_property(0, key, None, None);
                msgs.push(format!(
                    "Default {what} {cur} cleared (no other device found)"
                ));
            }
        }
    }
    msgs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_default_names() {
        assert_eq!(
            json_name("{ \"name\": \"alsa_output.x\" }").as_deref(),
            Some("alsa_output.x")
        );
        assert_eq!(
            json_name("{\"name\":\"tsunagi.stream\"}").as_deref(),
            Some("tsunagi.stream")
        );
        assert_eq!(json_name("{}"), None);
    }

    #[test]
    fn volumes_take_turns_by_side() {
        assert_eq!(channel_volumes([0.5, 1.0], 2), vec![0.5, 1.0]);
        assert_eq!(
            channel_volumes([0.5, 1.0], 5),
            vec![0.5, 1.0, 0.5, 1.0, 0.5]
        );
    }

    #[test]
    fn props_round_trip() {
        let b = props_pod(&[0.5, 0.25], true);
        let pod = Pod::from_bytes(&b).unwrap();
        let (v, m) = read_props(pod).unwrap();
        assert_eq!(v, vec![0.5, 0.25]);
        assert_eq!(m, Some(true));
    }
}
