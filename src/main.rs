use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use tsunagi::engine::{Cmd, Engine, Event, Options, Snapshot};
use tsunagi::graph::Dir;
use tsunagi::setup;

const HELP: &str = "\
Tsunagi patchbay: an audio patch bay for the terminal, on PipeWire.

Usage:
  tsunagi                 open the patch bay
  tsunagi --reset         remove Tsunagi's mixes and saved setup, and move a
                          default output or mic that points at a mix back to
                          a real device
  tsunagi --dump          print the mixes and wires Tsunagi has made right now
  tsunagi --headless      run the saved setup without the screen (Ctrl+C stops)

Options:
  --config PATH           use this setup file instead of
                          ~/.config/tsunagi/setup.toml
  --for SECS              with --headless: stop after SECS seconds
  --record FOLDER         with --headless: record the first mix that's on,
                          one file per pair and one mixed file
  --wait-for-route        only wire a new app after your sound settings have
                          given it its normal route
  --version               print the version
  --help                  print this
";

struct Args {
    mode: Mode,
    config: Option<PathBuf>,
    run_for: Option<u64>,
    record: Option<PathBuf>,
    wait_for_route: bool,
}

#[derive(PartialEq)]
enum Mode {
    Screen,
    Reset,
    Dump,
    Headless,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        mode: Mode::Screen,
        config: None,
        run_for: None,
        record: None,
        wait_for_route: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--reset" => a.mode = Mode::Reset,
            "--dump" => a.mode = Mode::Dump,
            "--headless" => a.mode = Mode::Headless,
            "--config" => a.config = Some(it.next().ok_or("--config needs a path")?.into()),
            "--for" => {
                let v = it.next().ok_or("--for needs a number of seconds")?;
                a.run_for = Some(
                    v.parse()
                        .map_err(|_| format!("--for: {v} isn't a number"))?,
                );
            }
            "--record" => a.record = Some(it.next().ok_or("--record needs a folder")?.into()),
            "--wait-for-route" => a.wait_for_route = true,
            "--version" | "-V" => {
                println!("tsunagi {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            other => return Err(format!("unknown option {other} (try tsunagi --help)")),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("tsunagi: {e}");
            return ExitCode::from(2);
        }
    };
    let path = args.config.clone().unwrap_or_else(setup::default_path);
    let result = match args.mode {
        Mode::Reset => reset(&path),
        Mode::Dump => {
            // Let `tsunagi --dump | head` end quietly instead of panicking.
            // SAFETY: setting a signal to its default action, before any threads start.
            unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
            dump()
        }
        Mode::Headless => headless(&args, &path),
        Mode::Screen => tsunagi::ui::run(
            &path,
            Options {
                wait_for_route: args.wait_for_route,
            },
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("tsunagi: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Connects and waits for the first look at the graph.
fn connect(opts: Options) -> anyhow::Result<(Engine, bool)> {
    tsunagi::stop_signal::install();
    let engine = Engine::start(opts)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match engine.wait(Duration::from_millis(100)) {
            Some(Event::Ready { other_instance }) => return Ok((engine, other_instance)),
            Some(Event::Stopped) => anyhow::bail!("PipeWire went away"),
            _ => {}
        }
    }
    anyhow::bail!("PipeWire didn't answer")
}

fn headless(args: &Args, path: &std::path::Path) -> anyhow::Result<()> {
    let setup = setup::load(path).map_err(anyhow::Error::msg)?;
    let (engine, other) = connect(Options {
        wait_for_route: args.wait_for_route,
    })?;
    if other {
        anyhow::bail!("Tsunagi is already open. Close it first.");
    }
    println!(
        "running {} mix(es) from {}",
        setup.mixes.len(),
        path.display()
    );
    let rec_plan = args.record.as_ref().map(|dir| record_plan(&setup, dir));
    engine.send(Cmd::Apply(setup));
    if let Some(p) = rec_plan {
        let (mix_id, plan) = p?;
        engine.send(Cmd::Record { mix_id, plan });
    }
    // Pick up changes to the setup file while running (handy for testing).
    let mtime = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut seen = mtime(path);
    let start = Instant::now();
    let mut last: Option<Snapshot> = None;
    let mut loudest: std::collections::BTreeMap<String, f32> = Default::default();
    loop {
        if tsunagi::stop_signal::asked()
            || args
                .run_for
                .is_some_and(|s| start.elapsed() >= Duration::from_secs(s))
        {
            break;
        }
        let now = mtime(path);
        if now != seen {
            seen = now;
            match setup::load(path) {
                Ok(s) => {
                    println!("setup file changed, applying");
                    engine.send(Cmd::Apply(s));
                }
                Err(e) => eprintln!("problem: {e}"),
            }
        }
        match engine.wait(Duration::from_millis(100)) {
            Some(Event::Graph(s)) => last = Some(s),
            Some(Event::Levels(l)) => {
                for (k, v) in l {
                    let e = loudest.entry(k).or_insert(0.0);
                    *e = e.max(v);
                }
            }
            Some(Event::Problem(p)) => eprintln!("problem: {p}"),
            Some(Event::Recording(r)) => match r {
                Ok(()) => println!("recording"),
                Err(e) => anyhow::bail!("couldn't start recording: {e}"),
            },
            Some(Event::Rec(tsunagi::record::News::TooLoud { pair, secs })) => {
                println!("pair {pair} hit the top at {secs:.1} s");
            }
            Some(Event::Rec(tsunagi::record::News::Failed(e))) => eprintln!("problem: {e}"),
            Some(Event::Stopped) => {
                println!("stopped");
                return Ok(());
            }
            _ => {}
        }
    }
    if args.record.is_some() {
        engine.send(Cmd::StopRecord);
        // Wait for the writer to finish its files.
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(Event::Rec(tsunagi::record::News::Done {
                files,
                secs,
                bytes,
                dropped,
            })) = engine.wait(Duration::from_millis(100))
            {
                println!("recorded {secs:.2} s, {bytes} bytes, {dropped} dropped:");
                for f in files {
                    println!("  {}", f.display());
                }
                break;
            }
        }
    }
    if let Some(s) = last {
        print_snapshot(&s);
    }
    println!("loudest level per meter:");
    for (k, v) in &loudest {
        println!("  {k} {v:.4}");
    }
    engine.stop();
    println!("stopped");
    Ok(())
}

/// For `--record`: every pair of the first mix that's on, plus a mixed file.
fn record_plan(
    setup: &setup::Setup,
    dir: &std::path::Path,
) -> anyhow::Result<(String, tsunagi::record::Plan)> {
    use tsunagi::record::{FileSpec, Plan, Take, file_safe, stamp};
    let Some(m) = setup.mixes.iter().find(|m| m.on) else {
        anyhow::bail!("--record: no mix is on");
    };
    let st = stamp();
    let name = file_safe(&m.name);
    let mut files: Vec<FileSpec> = (1..=m.pairs)
        .map(|p| FileSpec {
            path: dir.join(format!("{st} {name} {} {}.wav", p * 2 - 1, p * 2)),
            take: Take::Pair {
                pair: p,
                mono: false,
            },
        })
        .collect();
    files.push(FileSpec {
        path: dir.join(format!("{st} {name}.wav")),
        take: Take::Mixed,
    });
    Ok((
        m.id.clone(),
        Plan {
            folder: dir.to_path_buf(),
            files,
            format: setup.settings.record_format,
            channels: m.channels() as usize,
        },
    ))
}

fn dump() -> anyhow::Result<()> {
    let (engine, _) = connect(Options::default())?;
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut last = None;
    while Instant::now() < deadline {
        if let Some(Event::Graph(s)) = engine.wait(Duration::from_millis(50)) {
            last = Some(s);
        }
    }
    if let Some(s) = last {
        print_snapshot(&s);
    }
    engine.stop();
    Ok(())
}

fn print_snapshot(s: &Snapshot) {
    let g = &s.graph;
    let port_name = |id: u32| {
        g.ports
            .get(&id)
            .map(|p| {
                let n = g.nodes.get(&p.node).map(|n| n.name.as_str()).unwrap_or("?");
                format!("{n}:{}", p.name)
            })
            .unwrap_or_else(|| id.to_string())
    };
    println!("mixes:");
    for n in g
        .nodes
        .values()
        .filter(|n| tsunagi::graph::is_mix_node(&n.name))
    {
        let ins = g.ports_of(n.id, Dir::In).len();
        println!("  {} ({}, {} inputs)", n.name, n.class, ins);
    }
    println!("helpers:");
    for n in g
        .nodes
        .values()
        .filter(|n| n.name.starts_with(setup::NODE_PREFIX) && !tsunagi::graph::is_mix_node(&n.name))
    {
        println!("  {} ({})", n.name, n.class);
    }
    println!("wires touching tsunagi:");
    let mut lines: Vec<String> = g
        .links
        .values()
        .filter(|l| {
            [l.out_node, l.in_node].iter().any(|id| {
                g.nodes
                    .get(id)
                    .is_some_and(|n| n.name.starts_with(setup::NODE_PREFIX))
            })
        })
        .map(|l| {
            let who = if s.ours.contains(&(l.out_port, l.in_port)) {
                "tsunagi"
            } else {
                "other"
            };
            format!(
                "  {} -> {} [{who}]",
                port_name(l.out_port),
                port_name(l.in_port)
            )
        })
        .collect();
    lines.sort();
    for l in lines {
        println!("{l}");
    }
    println!(
        "defaults: output {} (configured {}), mic {} (configured {})",
        g.default_sink.as_deref().unwrap_or("-"),
        g.configured_sink.as_deref().unwrap_or("-"),
        g.default_source.as_deref().unwrap_or("-"),
        g.configured_source.as_deref().unwrap_or("-"),
    );
}

fn reset(path: &std::path::Path) -> anyhow::Result<()> {
    let (engine, other) = connect(Options::default())?;
    if other {
        anyhow::bail!("Tsunagi is open. Close it first, then run tsunagi --reset again.");
    }
    engine.send(Cmd::FixDefaults);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        match engine.wait(Duration::from_millis(100)) {
            Some(Event::DefaultsFixed(msgs)) => {
                for m in &msgs {
                    println!("{m}");
                }
                if msgs.is_empty() {
                    println!("Default output and mic are fine, nothing to move.");
                }
                break;
            }
            Some(Event::Stopped) => break,
            _ => {}
        }
    }
    engine.stop();
    match std::fs::remove_file(path) {
        Ok(()) => println!("Removed {}", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => println!("No saved setup to remove."),
        Err(e) => anyhow::bail!("couldn't remove {}: {e}", path.display()),
    }
    println!("Done. Tsunagi starts empty next time.");
    Ok(())
}
