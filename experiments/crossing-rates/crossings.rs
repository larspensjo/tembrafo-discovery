//! crossings - aggregate a counter file from sample-counters.ps1 to one
//! measured process tree (crossing rates, R05, R06).
//!
//! Build: rustc -O --edition 2021 crossings.rs -o <dir>\crossings.exe
//! Test:  rustc --edition 2021 --test crossings.rs -o <dir>\crossings_test.exe
//!
//! Usage: crossings <file.csv> (--machine | --workload | --root-pid N | --root-name NAME) [--allow-flagged]
//! A window whose workload failed or did not end, whose sampler did not
//! finish, or whose trace ended under the workload is refused unless
//! --allow-flagged is given; then each reason is printed as FLAGGED.
//!        crossings etw <xperf-dump.csv> (--machine | --root-start PID SAMPLER_PID | --root-name NAME) [--top N] [--root-lifetime] [--counter-window CSV [--allow-flagged]] [--dxg-kinds]
//! A flagged sampler run is refused as a counter window on the same terms.
//! The second form reads the dump `xperf -i x.etl -o x.csv` writes (etw.rs).
//! --root-start selects the one process with that pid that the sampler
//! (the CSV's sampler_pid) started inside the trace; --root-name selects
//! every process of an image name; --top prints image names of other
//! processes too.
//! --machine measures no tree: only the whole-machine rows and the sampler.
//!
//! Everything printed is an aggregate over the measured tree, over the
//! sampler itself, or over the whole machine. Profile reports also name
//! modules and the processes that readied threads.

mod etw;
mod profile;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;

/// Costs from the boundary probe, bare metal, 2026-12-07 (policy A, TSA
/// microcode `0x0a201211`; unprotected; old microcode), in ns.
const SYSCALL_NS: [(&str, f64); 3] = [("policy A + TSA", 189.10), ("old microcode", 44.01), ("unprotected", 20.46)];
const ROUND_TRIP_NS: [(&str, f64); 3] = [("policy A + TSA", 984.50), ("old microcode", 586.51), ("unprotected", 160.47)];

#[derive(Clone, Debug, Default, PartialEq)]
struct ProcRow {
    /// Creation time (UTC FILETIME), from the "elapsed time" counter's raw
    /// value; absent in files written before 2026-12-08.
    created: Option<u64>,
    ppid: u64,
    name: String,
    cpu_100ns: u64,
    page_faults: u64,
    io_read: u64,
    io_write: u64,
    io_other: u64,
}

#[derive(Debug, Default)]
struct Snapshot {
    t: f64,
    /// The wall clock (UTC FILETIME) when the snapshot began, if recorded.
    filetime: Option<u64>,
    syscalls: u64,
    cswitches: u64,
    procs: BTreeMap<u64, ProcRow>,
    threads: BTreeMap<(u64, u64, Option<u64>), u64>,
    gpu: BTreeMap<(u64, String, Option<String>), u64>,
    available_mb: Option<u64>,
}

#[derive(Debug, Default)]
struct Run {
    meta: BTreeMap<String, String>,
    snaps: Vec<Snapshot>,
}

fn num<T: std::str::FromStr>(s: &str, line: usize) -> Result<T, String> {
    s.trim().parse::<T>().map_err(|_| format!("line {}: cannot parse '{}'", line, s))
}

fn parse(text: &str) -> Result<Run, String> {
    let mut run = Run::default();
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let f: Vec<&str> = raw.split(',').collect();
        if f.len() < 2 {
            continue;
        }
        let t: f64 = num(f[1], n)?;
        match f[0] {
            "M" if f.len() >= 4 => {
                run.meta.insert(f[2].to_string(), f[3].to_string());
            }
            "S" if f.len() >= 4 => {
                let filetime = if f.len() >= 5 { Some(num(f[4], n)?) } else { None };
                run.snaps.push(Snapshot { t, filetime, syscalls: num(f[2], n)?, cswitches: num(f[3], n)?, ..Default::default() })
            }
            "P" | "T" | "G" | "F" => {
                let s = run.snaps.last_mut().ok_or(format!("line {}: row before the first S row", n))?;
                if (s.t - t).abs() > 1e-9 {
                    return Err(format!("line {}: row time {} differs from its snapshot's {}", n, t, s.t));
                }
                match f[0] {
                    "P" if f.len() >= 10 => {
                        let pid: u64 = num(f[2], n)?;
                        let row = ProcRow {
                            created: if f.len() >= 11 { Some(num(f[10], n)?) } else { None },
                            ppid: num(f[3], n)?,
                            name: f[4].to_string(),
                            cpu_100ns: num(f[5], n)?,
                            page_faults: num(f[6], n)?,
                            io_read: num(f[7], n)?,
                            io_write: num(f[8], n)?,
                            io_other: num(f[9], n)?,
                        };
                        if pid != 0 {
                            s.procs.insert(pid, row);
                        }
                    }
                    "T" if f.len() >= 5 => {
                        let created = f.get(5).map(|v| num(v, n)).transpose()?;
                        s.threads.insert((num(f[2], n)?, num(f[3], n)?, created), num(f[4], n)?);
                    }
                    "F" if f.len() >= 3 => {
                        s.available_mb = Some(num(f[2], n)?);
                    }
                    "G" if f.len() >= 5 => {
                        let engine = f.get(5).map(|id| id.to_string());
                        *s.gpu.entry((num(f[2], n)?, f[3].to_string(), engine)).or_insert(0) += num::<u64>(f[4], n)?;
                    }
                    _ => return Err(format!("line {}: too few fields", n)),
                }
            }
            _ => return Err(format!("line {}: unknown row", n)),
        }
    }
    if run.snaps.len() < 2 {
        return Err("fewer than two snapshots".into());
    }
    Ok(run)
}

// The timeout is checked after a complete snapshot. If a trailing group
// lacks the F row seen in earlier groups, its required counters are incomplete.
// In files with no F rows there is no completion marker beyond a parsed snapshot.
fn last_complete_snapshot(run: &Run) -> usize {
    run.snaps.iter().rposition(|s| s.available_mb.is_some()).unwrap_or(run.snaps.len() - 1)
}

/// The snapshots that bound the window: the last one at or before
/// `window_start`, and the first one at or after `window_end`.
fn window(run: &Run) -> Result<(usize, usize), String> {
    let get = |k: &str| -> Result<f64, String> { run.meta.get(k).ok_or(format!("no {} in the file", k))?.parse::<f64>().map_err(|_| format!("bad {}", k)) };
    let ws = get("window_start")?;
    let a = run.snaps.iter().rposition(|s| s.t <= ws).unwrap_or(0);
    let b = if run.meta.contains_key("window_end") {
        let we = get("window_end")?;
        run.snaps.iter().position(|s| s.t >= we).unwrap_or(run.snaps.len() - 1)
    } else {
        last_complete_snapshot(run)
    };
    if b <= a {
        return Err("the window holds no interval".into());
    }
    Ok((a, b))
}

/// One process. With creation times, a pid and its creation time; a
/// process that replaced another of the same name and creator between two
/// samples is then a second instance. Without them (files before
/// 2026-12-08), a pid with the same name and creator over consecutive
/// snapshots, which merges such a replacement.
#[derive(Clone, Debug, PartialEq)]
struct Inst {
    pid: u64,
    ppid: u64,
    name: String,
    created: Option<u64>,
    first: usize,
    last: usize,
}

/// The instances seen in snapshots a..=b, and for each (pid, snapshot) the
/// instance alive then.
fn instances(run: &Run, a: usize, b: usize) -> (Vec<Inst>, BTreeMap<(u64, usize), usize>) {
    let mut v: Vec<Inst> = Vec::new();
    let mut open: BTreeMap<u64, usize> = BTreeMap::new();
    let mut at = BTreeMap::new();
    for i in a..=b {
        for (pid, p) in &run.snaps[i].procs {
            let cont = open.get(pid).copied().filter(|&k| match (v[k].created, p.created) {
                (Some(a), Some(b)) => a == b,
                (None, None) => v[k].last + 1 == i && v[k].name == p.name && v[k].ppid == p.ppid,
                _ => false,
            });
            let k = match cont {
                Some(k) => {
                    v[k].last = i;
                    k
                }
                None => {
                    v.push(Inst { pid: *pid, ppid: p.ppid, name: p.name.clone(), created: p.created, first: i, last: i });
                    open.insert(*pid, v.len() - 1);
                    v.len() - 1
                }
            };
            at.insert((*pid, i), k);
        }
    }
    (v, at)
}

/// The creator of `c`. With creation times: the instance with the creator
/// pid created last at or before `c` (a pid is not reused while its holder
/// lives). Without them: a tree-independent guess is not possible, so None.
fn creator(inst: &[Inst], c: &Inst) -> Option<usize> {
    let born = c.created?;
    inst.iter().enumerate().filter(|(_, p)| p.pid == c.ppid && p.created.is_some_and(|t| t <= born) && !std::ptr::eq(*p, c)).max_by_key(|(_, p)| p.created).map(|(k, _)| k)
}

/// The instances whose creator chain reaches a root, and the number of
/// links that rest on an unseen interval: the creator was last seen before
/// the child was created, so a process that lived between two samples could
/// have held the pid instead. Without creation times, a child joins only if
/// its creator pid belongs to a tree instance seen no later than the child
/// and alive at the child's first snapshot or the one before it.
fn tree(run: &Run, inst: &[Inst], roots: &BTreeSet<usize>) -> (BTreeSet<usize>, usize) {
    let mut set = roots.clone();
    let mut uncertain = 0;
    loop {
        let before = set.len();
        for (k, c) in inst.iter().enumerate() {
            if set.contains(&k) {
                continue;
            }
            let joined = if c.created.is_some() {
                match creator(inst, c) {
                    Some(j) if set.contains(&j) => {
                        let last_seen = run.snaps[inst[j].last].filetime;
                        if last_seen.is_some_and(|t| t < c.created.unwrap()) {
                            uncertain += 1;
                        }
                        true
                    }
                    _ => false,
                }
            } else {
                set.iter().any(|&j| {
                    let p = &inst[j];
                    p.created.is_none() && p.pid == c.ppid && p.pid != c.pid && p.first <= c.first && p.last + 1 >= c.first
                })
            };
            if joined {
                set.insert(k);
            }
        }
        if set.len() == before {
            return (set, uncertain);
        }
    }
}

/// Sum over the selected instances of (last value seen in snapshots
/// a+1..=b) minus (value at snapshot a, if the instance was alive then).
/// `get` returns, for a snapshot, the (pid, sub-key) -> value rows; rows are
/// attributed to the instance alive at that snapshot.
fn delta<K: Ord + Clone>(run: &Run, a: usize, b: usize, at: &BTreeMap<(u64, usize), usize>, rows: impl Fn(&Snapshot) -> Vec<(u64, K, u64)>, keep: impl Fn(usize) -> bool) -> u64 {
    let mut last: BTreeMap<(usize, K), u64> = BTreeMap::new();
    let mut base: BTreeMap<(usize, K), u64> = BTreeMap::new();
    for i in a..=b {
        for (pid, k, val) in rows(&run.snaps[i]) {
            let Some(&ins) = at.get(&(pid, i)) else { continue };
            if !keep(ins) {
                continue;
            }
            if i == a {
                base.insert((ins, k), val);
            } else {
                last.insert((ins, k), val);
            }
        }
    }
    last.iter().map(|(key, v)| v.saturating_sub(base.get(key).copied().unwrap_or(0))).sum()
}

#[derive(Debug, Default, PartialEq)]
struct Totals {
    seconds: f64,
    assumed_widths: Vec<(&'static str, u32)>,
    /// Whether processes were told apart by creation time.
    by_creation_time: bool,
    uncertain_links: usize,
    procs_in_tree: usize,
    names: BTreeMap<String, usize>,
    cpu_s: f64,
    cswitches: u64,
    page_faults: u64,
    io_read: u64,
    io_write: u64,
    io_other: u64,
    gpu: BTreeMap<String, f64>,
    gpu_ambiguous: bool,
    sampler_cpu_s: f64,
    sampler_cswitches: u64,
    sys_syscalls: u64,
    sys_cswitches: u64,
    min_available_mb: Option<u64>,
}

/// Which processes are the roots of the measured tree.
#[derive(Clone, Debug, PartialEq)]
enum Roots {
    Machine,
    /// The workload: the instance with this pid created by the sampler.
    Workload(u64),
    Pid(u64),
    Name(String),
}

fn counter_width(run: &Run, name: &'static str, mut values: impl Iterator<Item = u64>, assumed: &mut Vec<(&'static str, u32)>) -> Result<u32, String> {
    if let Some(kind) = run.meta.get(&format!("counter_type_{}", name)) {
        if kind.ends_with("32") { return Ok(32); }
        if kind.ends_with("64") { return Ok(64); }
        return Err(format!("unknown counter width for {}: {}", name, kind));
    }
    let bits = if values.any(|v| v > u32::MAX as u64) { 64 } else { 32 };
    assumed.push((name, bits));
    Ok(bits)
}

fn counter_delta(before: u64, after: u64, bits: u32) -> u64 {
    // At most one wrap between adjacent readings of a 32-bit counter.
    if bits == 32 { (after as u32).wrapping_sub(before as u32) as u64 } else { after.saturating_sub(before) }
}

fn thread_switches(run: &Run, a: usize, b: usize, at: &BTreeMap<(u64, usize), usize>, bits: u32, keep: impl Fn(usize) -> bool) -> u64 {
    let mut previous = BTreeMap::new();
    let mut count = 0;
    for i in a..=b {
        for (&(pid, tid, created), &value) in &run.snaps[i].threads {
            let Some(&ins) = at.get(&(pid, i)) else { continue };
            if keep(ins) {
                let prior = previous.insert((ins, tid, created), (i, value));
                if i == a { continue; }
                // A lifetime first seen after the baseline counts from zero.
                // Without creation time, a gap or a drop implies a new lifetime.
                count += match prior {
                    Some((j, before)) if created.is_some() || (j + 1 == i && before <= value) =>
                        counter_delta(before, value, bits),
                    _ => value,
                };
            }
        }
    }
    count
}

fn totals(run: &Run, roots: &Roots) -> Result<Totals, String> {
    let (a, b) = window(run)?;
    let (inst, at) = instances(run, a, b);
    let sampler: u64 = run.meta.get("sampler_pid").and_then(|v| v.parse().ok()).unwrap_or(u64::MAX);
    let root_set: BTreeSet<usize> = match roots {
        Roots::Machine => BTreeSet::new(),
        Roots::Workload(w) => {
            let started: Option<u64> = run.meta.get("workload_created").and_then(|v| v.parse().ok());
            inst.iter().enumerate().filter(|(_, i)| i.pid == *w && i.ppid == sampler && started.map_or(true, |s| i.created == Some(s))).map(|(k, _)| k).collect()
        }
        Roots::Pid(p) => inst.iter().enumerate().filter(|(_, i)| i.pid == *p).map(|(k, _)| k).collect(),
        Roots::Name(n) => inst.iter().enumerate().filter(|(_, i)| i.name.to_lowercase() == n.to_lowercase()).map(|(k, _)| k).collect(),
    };
    if root_set.is_empty() && *roots != Roots::Machine {
        return Err(format!("no root process {:?} in the window", roots));
    }
    let (set, uncertain_links) = tree(run, &inst, &root_set);
    if set.iter().any(|&k| inst[k].pid == sampler) {
        return Err("the sampler is inside the measured tree".into());
    }
    let mut names = BTreeMap::new();
    for &k in &set {
        *names.entry(inst[k].name.clone()).or_insert(0) += 1;
    }
    let inset = |k: usize| set.contains(&k);
    let procs = |f: fn(&ProcRow) -> u64| move |s: &Snapshot| s.procs.iter().map(|(pid, r)| (*pid, (), f(r))).collect::<Vec<_>>();
    let p = |f: fn(&ProcRow) -> u64| delta(run, a, b, &at, procs(f), inset);
    let mut gpu = BTreeMap::new();
    let gpu_ambiguous = run.snaps[a..=b].iter().any(|s| s.gpu.keys().any(|k| k.2.is_none()));
    let engines: BTreeSet<String> = run.snaps[a..=b].iter().flat_map(|s| s.gpu.keys().map(|k| k.1.clone())).collect();
    for e in engines {
        // An engine has a fixed type. Missing identities retain the old per-type sum.
        let rows = |s: &Snapshot| s.gpu.iter().filter(|(k, _)| k.1 == e)
            .map(|((pid, _, engine), v)| (*pid, engine.clone(), *v)).collect::<Vec<_>>();
        let ns = delta(run, a, b, &at, rows, inset);
        gpu.insert(e, ns as f64 / 1e7);
    }
    let is_sampler = |k: usize| inst[k].pid == sampler;
    let mut assumed_widths = Vec::new();
    let calls = counter_width(run, "syscalls", run.snaps.iter().map(|s| s.syscalls), &mut assumed_widths)?;
    let switches = counter_width(run, "cswitches", run.snaps.iter().map(|s| s.cswitches), &mut assumed_widths)?;
    let threads = counter_width(run, "thread_cswitches", run.snaps.iter().flat_map(|s| s.threads.values().copied()), &mut assumed_widths)?;
    let machine = |get: fn(&Snapshot) -> u64, bits| run.snaps[a..=b].windows(2)
        .map(|pair| counter_delta(get(&pair[0]), get(&pair[1]), bits)).sum();
    Ok(Totals {
        assumed_widths,
        seconds: run.snaps[b].t - run.snaps[a].t,
        by_creation_time: inst.iter().all(|i| i.created.is_some()),
        uncertain_links,
        procs_in_tree: set.len(),
        names,
        cpu_s: p(|r| r.cpu_100ns) as f64 / 1e7,
        cswitches: thread_switches(run, a, b, &at, threads, inset),
        page_faults: p(|r| r.page_faults),
        io_read: p(|r| r.io_read),
        io_write: p(|r| r.io_write),
        io_other: p(|r| r.io_other),
        gpu,
        gpu_ambiguous,
        sampler_cpu_s: delta(run, a, b, &at, procs(|r| r.cpu_100ns), is_sampler) as f64 / 1e7,
        sampler_cswitches: thread_switches(run, a, b, &at, threads, is_sampler),
        sys_syscalls: machine(|s| s.syscalls, calls),
        sys_cswitches: machine(|s| s.cswitches, switches),
        min_available_mb: run.snaps[a..=b].iter().filter_map(|s| s.available_mb).min(),
    })
}

/// Reasons the window cannot be taken at face value: a workload that
/// failed, a sampler that did not finish, a trace that ended under it.
fn flags(run: &Run) -> Vec<String> {
    let mut f = Vec::new();
    let m = |k: &str| run.meta.get(k);
    if m("workload_pid").is_some() {
        match m("workload_exit").map(String::as_str) {
            None => f.push("no workload_exit: the workload did not end inside the sampler's run".to_string()),
            Some("0") => {}
            Some(x) => f.push(format!("workload_exit is {}: the workload failed", x)),
        }
    }
    if m("window_end").is_none() {
        let t = run.snaps[last_complete_snapshot(run)].t;
        f.push(format!("no window_end; the window ends at the last snapshot, t={}", t));
    }
    if m("done").is_none() {
        f.push("no done mark: the sampler did not finish".to_string());
    }
    if let Some(t) = m("ready_gone") {
        f.push(format!("ready_gone at {} s: the trace ended while the workload ran", t));
    }
    f
}

// Marks that do not refuse a window but are printed with it.
fn notes(run: &Run) -> Vec<String> {
    let mut n = Vec::new();
    if let Some(t) = run.meta.get("ready_gone_order_unknown") {
        n.push(format!("ready_gone_order_unknown at {} s: the trace and the workload both ended between two samples, in an unknown order; whether the trace covers the workload's end shows only in the trace (its P-End)", t));
    }
    n
}

fn roots_for(run: &Run, args: &[String]) -> Result<Roots, String> {
    match args.first().map(String::as_str) {
        Some("--machine") => Ok(Roots::Machine),
        Some("--workload") => Ok(Roots::Workload(run.meta.get("workload_pid").ok_or("no workload_pid in the file")?.parse::<u64>().map_err(|_| "bad workload_pid")?)),
        Some("--root-pid") => Ok(Roots::Pid(args.get(1).ok_or("--root-pid needs a value")?.parse::<u64>().map_err(|_| "bad --root-pid")?)),
        Some("--root-name") => Ok(Roots::Name(args.get(1).ok_or("--root-name needs a value")?.to_string())),
        _ => Err("give --machine, --workload, --root-pid N or --root-name NAME".into()),
    }
}

fn report(t: &Totals) {
    let s = t.seconds;
    println!("window: {:.2} s", s);
    for (name, bits) in &t.assumed_widths {
        println!("{}: assumed {}-bit counter from raw values (no counter type recorded)", name, bits);
    }
    if t.by_creation_time {
        println!("processes told apart by pid and creation time; tree links resting on an unseen interval: {}", t.uncertain_links);
    } else {
        println!("no creation times in this file: processes told apart by pid, name and creator over consecutive samples, which merges a replacement between two samples");
    }
    println!("measured tree: {} processes ({})", t.procs_in_tree, t.names.iter().map(|(n, c)| format!("{} x{}", n, c)).collect::<Vec<_>>().join(", "));
    println!("tree CPU time: {:.2} s ({:.2} cores on average)", t.cpu_s, t.cpu_s / s);
    println!();
    println!("{:<34} {:>12} {:>12}", "counted (tree unless marked)", "total", "per second");
    let row = |name: &str, v: f64| println!("{:<34} {:>12.0} {:>12.0}", name, v, v / s);
    row("context switches", t.cswitches as f64);
    row("I/O read operations", t.io_read as f64);
    row("I/O write operations", t.io_write as f64);
    row("I/O other operations", t.io_other as f64);
    row("page faults", t.page_faults as f64);
    row("system calls (whole machine)", t.sys_syscalls as f64);
    row("context switches (whole machine)", t.sys_cswitches as f64);
    if t.gpu_ambiguous {
        println!("GPU figure is ambiguous: engines without identities were summed by type before differencing");
    }
    for (e, sec) in &t.gpu {
        println!("{:<34} {:>11.3}s {:>11.1}%", format!("GPU {} engine busy", e), sec, 100.0 * sec / s);
    }
    if let Some(mb) = t.min_available_mb {
        println!("lowest available memory in the window: {} MB (whole machine)", mb);
    }
    println!("sampler: {:.2} s CPU ({:.1} % of one core), {} context switches", t.sampler_cpu_s, 100.0 * t.sampler_cpu_s / s, t.sampler_cswitches);
    println!();
    let io = (t.io_read + t.io_write + t.io_other) as f64;
    println!("cost as a share of one core (rate x cost); and of the tree's CPU time");
    for ((lbl, sc), (_, rt)) in SYSCALL_NS.iter().zip(ROUND_TRIP_NS.iter()) {
        let sys = t.sys_syscalls as f64 * sc * 1e-9;
        let ior = io * rt * 1e-9;
        println!(
            "  {:<16} whole-machine system calls x {:>6.1} ns: {:>6.2} % of a core | tree I/O ops as round trips x {:>6.1} ns: {:>6.3} % of a core, {:>6.3} % of tree CPU",
            lbl, sc, 100.0 * sys / s, rt, 100.0 * ior / s, if t.cpu_s > 0.0 { 100.0 * ior / t.cpu_s } else { 0.0 }
        );
    }
}

fn etw_main(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("usage: crossings etw <xperf-dump.csv> (--machine | --root-start PID SAMPLER_PID | --root-name NAME) [--top N] [--root-lifetime] [--counter-window CSV [--allow-flagged]] [--dxg-kinds]")?;
    let counter = args.iter().position(|a| a == "--counter-window").map(|i| {
        let path = args.get(i + 1).ok_or("--counter-window needs a sampler CSV")?;
        let csv = fs::read_to_string(path).map_err(|e| format!("cannot read the sampler CSV: {e}"))?;
        profile::CounterWindow::from_csv(&csv, args.iter().any(|a| a == "--allow-flagged"))
    }).transpose().map_err(|e| format!("counter window unavailable: {e}"))?;
    let mut profile = profile::Profile::new(args.iter().any(|a| a == "--root-lifetime"), counter);
    let file = fs::File::open(path).map_err(|e| format!("cannot open the dump: {}", e))?;
    let (_, c) = etw::read_observed(std::io::BufReader::with_capacity(1 << 20, file), &mut profile)?;
    let mut root = None;
    let mut named_root = None;
    let set = match args.get(1).map(String::as_str) {
        Some("--machine") => None,
        Some("--root-start") => {
            let n = |i: usize, what: &str| -> Result<u64, String> { args.get(i).ok_or(format!("--root-start needs {}", what))?.parse::<u64>().map_err(|_| format!("bad {}", what)) };
            let r = etw::root_by_start(&c, n(2, "the workload pid")?, n(3, "the sampler pid")?)?;
            root = Some(r);
            Some(etw::tree(&c, &[r].into()))
        }
        Some("--root-name") => {
            let roots = etw::roots_by_name(&c, args.get(2).ok_or("--root-name needs a value")?);
            if roots.is_empty() {
                return Err("no process of that name in the trace".into());
            }
            if roots.len() == 1 { named_root = roots.first().copied(); }
            Some(etw::tree(&c, &roots))
        }
        _ => return Err("give --machine, --root-start PID SAMPLER_PID or --root-name NAME".into()),
    };
    etw::report(&c, set.as_ref(), root, &SYSCALL_NS, &ROUND_TRIP_NS);
    if args.iter().any(|a| a == "--dxg-kinds") {
        println!();
        for line in etw::dxg_kind_lines(&c, set.as_ref()) { println!("{line}"); }
    }
    if let Some(i) = args.iter().position(|a| a == "--top") {
        let n = args.get(i + 1).ok_or("--top needs a value")?.parse::<usize>().map_err(|_| "bad --top")?;
        println!();
        etw::report_top(&c, n);
    }
    for line in profile.lines(&c, set.as_ref(), root.or(named_root)) {
        println!("{line}");
    }
    for line in profile.window_lines(&c, set.as_ref())? {
        println!("{line}");
    }
    Ok(())
}

/// The flags and notes of a run that may be analysed: refused when it is
/// flagged unless `allow_flagged`. Shared by the counter CLI and the ETW
/// counter window, so both refuse the same runs with the same words.
fn checked_marks(run: &Run, allow_flagged: bool) -> Result<(Vec<String>, Vec<String>), String> {
    let reasons = flags(run);
    if !reasons.is_empty() && !allow_flagged {
        return Err(format!("the window is flagged ({}); give --allow-flagged to analyse it anyway", reasons.join("; ")));
    }
    Ok((reasons, notes(run)))
}

fn analyze(run: &Run, args: &[String]) -> Result<Totals, String> {
    let (reasons, notes) = checked_marks(run, args.iter().any(|a| a == "--allow-flagged"))?;
    for reason in reasons { println!("FLAGGED: {}", reason); }
    for note in notes { println!("NOTE: {}", note); }
    let rest: Vec<String> = args.iter().filter(|a| *a != "--allow-flagged").cloned().collect();
    let roots = roots_for(run, &rest)?;
    totals(run, &roots)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("etw") {
        if let Err(e) = etw_main(&args[1..]) {
            eprintln!("crossings: {}", e);
            std::process::exit(2);
        }
        return;
    }
    let result = (|| {
        let path = args.first().ok_or("usage: crossings <file.csv> (--machine | --workload | --root-pid N | --root-name NAME) [--allow-flagged]")?;
        let text = fs::read_to_string(path).map_err(|e| format!("cannot read the file: {}", e))?;
        let run = parse(&text)?;
        analyze(&run, &args[1..])
    })();
    match result {
        Ok(t) => report(&t),
        Err(e) => {
            eprintln!("crossings: {}", e);
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flagged_timeout_ends_at_the_last_complete_snapshot() {
        let csv = "M,0,sampler_pid,99
S,0,10,20
F,0,7000
M,0.5,workload_pid,10
M,0.5,window_start,0.5
S,2,17,29
P,2,10,99,root,100,0,0,0,0
F,2,7000";
        let count = |text| {
            let run = parse(text).unwrap();
            assert!(!flags(&run).is_empty(), "the default CLI must refuse this file");
            totals(&run, &Roots::Workload(10)).map(|t| (t.seconds, t.sys_syscalls, t.sys_cswitches))
        };
        assert_eq!(count(csv), Ok((2.0, 7, 9)));
        assert_eq!(count(&(csv.to_owned() + "\nS,3,200,300")), Ok((2.0, 7, 9)));
        let run = parse(csv).unwrap();
        assert!(analyze(&run, &["--workload".into()]).unwrap_err().contains("give --allow-flagged"));
        let partial = analyze(&run, &["--workload".into(), "--allow-flagged".into()]).unwrap();
        assert_eq!(partial.seconds, 2.0);
        assert!(flags(&run).iter().any(|r| r == "no window_end; the window ends at the last snapshot, t=2"));
    }

    #[test]
    fn gpu_engines_are_differenced_before_grouping_by_type() {
        let csv = "M,0,window_start,0
M,0,window_end,2
S,0,0,0
P,0,1,0,root,0,0,0,0,0
G,0,1,3D,10000000,eng_0
G,0,1,3D,10000000,eng_1
S,1,0,0
P,1,1,0,root,0,0,0,0,0
G,1,1,3D,15000000,eng_0
G,1,1,3D,11000000,eng_1
S,2,0,0
P,2,1,0,root,0,0,0,0,0
G,2,1,3D,12000000,eng_1";
        let tree = |text: &str| totals(&parse(text).unwrap(), &Roots::Pid(1)).unwrap();
        assert_eq!(tree(csv).gpu["3D"], 0.7);
        assert!(!tree(csv).gpu_ambiguous);
        let legacy = csv.replace(",eng_0", "").replace(",eng_1", "");
        assert_eq!(tree(&legacy).gpu["3D"], 0.0);
        assert!(tree(&legacy).gpu_ambiguous);
    }

    #[test]
    fn reused_tid_counts_each_thread_lifetime() {
        let csv = "M,0,window_start,0
M,0,window_end,4
S,0,0,0
P,0,1,0,root,0,0,0,0,0
T,0,1,77,50
S,1,0,0
P,1,1,0,root,0,0,0,0,0
T,1,1,77,100
S,2,0,0
P,2,1,0,root,0,0,0,0,0
S,3,0,0
P,3,1,0,root,0,0,0,0,0
T,3,1,77,10
S,4,0,0
P,4,1,0,root,0,0,0,0,0
T,4,1,77,16";
        let count = |text: &str| totals(&parse(text).unwrap(), &Roots::Pid(1)).unwrap().cswitches;
        assert_eq!(count(&csv.replace("window_end,4", "window_end,3")), 60);
        assert_eq!(count(csv), 66);
        let reset = csv.replace("S,3,0,0", "T,2,1,77,110\nS,3,0,0");
        assert_eq!(count(&reset), 76);
        let created = csv.replace("77,50", "77,50,123").replace("77,100", "77,100,123")
            .replace("77,10\n", "77,110,123\n").replace("77,16", "77,120,456");
        assert_eq!(count(&created), 180, "same creation time across the gap, then a different thread");
    }

    #[test]
    fn adjacent_counter_deltas_include_32_bit_rollovers() {
        let csv = "M,0,window_start,0
M,0,window_end,1
M,0,counter_type_syscalls,RateOfCountsPerSecond32
M,0,counter_type_cswitches,RateOfCountsPerSecond32
M,0,counter_type_thread_cswitches,RateOfCountsPerSecond32
S,0,4294967290,4294967290
P,0,1,0,root,0,0,0,0,0
T,0,1,77,4294967290,101
S,1,7,9
P,1,1,0,root,0,0,0,0,0
T,1,1,77,9,101";
        let count = |text: &str| {
            let t = totals(&parse(text).unwrap(), &Roots::Pid(1)).unwrap();
            (t.sys_syscalls, t.sys_cswitches, t.cswitches)
        };
        assert_eq!(count(csv), (13, 15, 15));
        let twice = csv.replace("window_end,1", "window_end,3")
            + "\nS,2,4294967290,4294967290\nP,2,1,0,root,0,0,0,0,0\nT,2,1,77,4294967290,101"
            + "\nS,3,7,9\nP,3,1,0,root,0,0,0,0,0\nT,3,1,77,9,101";
        let wrap = 1u64 << 32;
        assert_eq!(count(&twice), (wrap + 13, wrap + 15, wrap + 15));
        let legacy = csv.lines().filter(|l| !l.contains("counter_type")).collect::<Vec<_>>().join("\n");
        assert_eq!(count(&legacy), (13, 15, 15));
        let wide = csv.replace("Second32", "Second64").replace("S,1,7,9", "S,1,4294967303,4294967305")
            .replace("77,9,101", "77,4294967305,101");
        assert_eq!(count(&wide), (13, 15, 15));
        let legacy_wide = legacy.replace("S,1,7,9", "S,1,8589934599,8589934601").replace("77,9,101", "77,8589934601,101");
        assert_eq!(count(&legacy_wide), (wrap + 13, wrap + 15, wrap + 15));
        let t = totals(&parse(&legacy_wide).unwrap(), &Roots::Pid(1)).unwrap();
        assert_eq!(t.assumed_widths, [("syscalls", 64), ("cswitches", 64), ("thread_cswitches", 64)]);
    }

    // pid 10 is the root; 11 its child, born after the first snapshot; 12
    // a grandchild seen once; 20 an unrelated process; 99 the sampler.
    const RUN: &str = "\
M,0.0,sampler_pid,99
S,0.0,1000,500
P,0.0,20,1,other,100,5,1,1,1
P,0.0,99,1,pwsh,0,0,0,0,0
T,0.0,20,1,7
M,0.5,workload_pid,10
M,0.5,window_start,0.5
S,1.0,1300,600
P,1.0,10,99,cargo,20000000,10,2,3,4
P,1.0,11,10,rustc,10000000,20,5,0,1
P,1.0,20,1,other,200,6,9,9,9
T,1.0,10,1,40
T,1.0,11,2,60
G,1.0,10,3d,1000
S,2.0,1700,700
P,1.0,99,1,pwsh,50000,0,0,0,0
P,2.0,10,99,cargo,30000000,12,2,3,6
P,2.0,12,11,link,5000000,4,1,1,0
T,2.0,10,1,50
T,2.0,12,3,9
G,2.0,10,3d,3000
F,2.0,9000
M,2.5,window_end,2.5
S,3.0,1800,800
P,3.0,10,99,cargo,30000000,12,2,3,6
";

    #[test]
    fn rows_with_a_time_other_than_their_snapshot_are_refused() {
        assert!(parse(RUN).is_err(), "the P row at 1.0 after the S row at 2.0 must be refused");
    }

    fn good() -> Run {
        parse(&RUN.replace("P,1.0,99,1,pwsh,50000,0,0,0,0\n", "")).unwrap()
    }

    #[test]
    fn the_window_is_bounded_by_the_snapshots_around_its_marks() {
        assert_eq!(window(&good()).unwrap(), (0, 3));
    }

    #[test]
    fn the_tree_follows_creator_ids_and_leaves_others_out() {
        let run = good();
        let (inst, _) = instances(&run, 0, 3);
        let roots: BTreeSet<usize> = inst.iter().enumerate().filter(|(_, i)| i.pid == 10).map(|(k, _)| k).collect();
        let pids: BTreeSet<u64> = tree(&run, &inst, &roots).0.iter().map(|&k| inst[k].pid).collect();
        assert_eq!(pids, [10, 11, 12].into());
    }

    #[test]
    fn totals_take_the_last_value_seen_and_subtract_only_what_existed_at_the_start() {
        let run = good();
        let t = totals(&run, &Roots::Workload(10)).unwrap();
        assert_eq!(t.cpu_s, (30000000 + 10000000 + 5000000) as f64 / 1e7);
        assert_eq!(t.cswitches, 50 + 60 + 9);
        assert_eq!(t.page_faults, 12 + 20 + 4);
        assert_eq!((t.io_read, t.io_write, t.io_other), (2 + 5 + 1, 3 + 0 + 1, 6 + 1 + 0));
        assert_eq!(t.sys_syscalls, 800);
        assert_eq!(t.gpu.get("3d"), Some(&(3000.0 / 1e7)));
        assert_eq!(t.procs_in_tree, 3);
        assert_eq!(t.min_available_mb, Some(9000));
        assert!(!t.names.contains_key("other"));
    }

    #[test]
    fn a_process_present_at_the_start_counts_only_its_increase() {
        let run = good();
        let t = totals(&run, &Roots::Pid(20)).unwrap();
        assert_eq!(t.io_read, 9 - 1);
        assert_eq!(t.cswitches, 0, "thread 20/1 was seen only at the start");
    }

    #[test]
    fn the_sampler_inside_the_tree_is_refused() {
        let run = good();
        assert!(totals(&run, &Roots::Pid(99)).is_err());
    }

    // Pid reuse, as in build B3 on 2026-12-07. codex (40) runs from the
    // start; its creator pid 7 died long ago and a rustc of the build gets
    // pid 7 later. rustc 11 exits and pid 11 is reused by an unrelated node.
    // link (12) names pid 7 as creator two snapshots after rustc 7 was last
    // seen.
    const REUSE: &str = "M,0.0,sampler_pid,99
S,0.0,0,0
P,0.0,40,7,codex,100,0,0,0,50
M,0.5,workload_pid,10
M,0.5,window_start,0.5
S,1.0,0,0
P,1.0,10,99,cargo,100,0,0,0,1
P,1.0,7,10,rustc,50,0,0,0,2
P,1.0,40,7,codex,200,0,0,0,60
S,2.0,0,0
P,2.0,10,99,cargo,200,0,0,0,1
P,2.0,11,10,rustc,70,0,0,0,3
P,2.0,40,7,codex,300,0,0,0,70
S,3.0,0,0
P,3.0,10,99,cargo,300,0,0,0,1
P,3.0,11,77,node,999,0,0,0,999
P,3.0,12,7,link,5,0,0,0,4
P,3.0,40,7,codex,400,0,0,0,80
M,3.5,window_end,3.5
S,4.0,0,0
P,4.0,10,99,cargo,300,0,0,0,1
";

    #[test]
    fn a_reused_pid_does_not_pull_unrelated_processes_into_the_tree() {
        let run = parse(REUSE).unwrap();
        let t = totals(&run, &Roots::Workload(10)).unwrap();
        let names: Vec<(&str, usize)> = t.names.iter().map(|(n, c)| (n.as_str(), *c)).collect();
        assert_eq!(names, vec![("cargo", 1), ("rustc", 2)], "codex, the reused node and the late link stay out");
        assert_eq!(t.cpu_s, (300 + 50 + 70) as f64 / 1e7);
        assert_eq!(t.io_other, 1 + 2 + 3);
    }

    // With creation times (sampler of 2026-12-08 on). rustc 11 (created
    // 1100) is replaced between two samples by another rustc 11 of the same
    // creator (created 2000). rustc 7 (1200) ends; node reuses pid 7 (1800)
    // and creates x (1900), first seen after both. The review's two cases.
    const CREATED: &str = "M,0.0,sampler_pid,99
M,0.0,workload_created,1000
S,0.0,0,0,500
P,0.0,40,7,codex,0,0,0,0,0,100
M,0.5,workload_pid,10
M,0.5,window_start,0.5
S,1.0,0,0,1500
P,1.0,10,99,cargo,100,0,0,0,1,1000
P,1.0,11,10,rustc,50,0,0,0,120,1100
P,1.0,7,10,rustc,30,0,0,0,5,1200
S,2.0,0,0,2500
P,2.0,10,99,cargo,200,0,0,0,1,1000
P,2.0,11,10,rustc,10,0,0,0,20,2000
P,2.0,7,77,node,999,0,0,0,999,1800
P,2.0,13,7,x,5,0,0,0,999,1900
M,2.5,window_end,2.5
M,2.6,workload_exit,0
S,3.0,0,0,3500
P,3.0,10,99,cargo,300,0,0,0,1,1000
M,3.1,done,3.1
";

    #[test]
    fn a_replacement_between_samples_is_a_second_process() {
        let t = totals(&parse(CREATED).unwrap(), &Roots::Workload(10)).unwrap();
        let names: Vec<(&str, usize)> = t.names.iter().map(|(n, c)| (n.as_str(), *c)).collect();
        assert_eq!(names, vec![("cargo", 1), ("rustc", 3)], "two rustc under pid 11, one under pid 7; node and x stay out");
        assert_eq!(t.io_other, 1 + 120 + 20 + 5, "both rustc 11 counted in full, x's 999 not at all");
    }

    #[test]
    fn the_workload_root_must_match_its_recorded_start() {
        let run = parse(&CREATED.replace("workload_created,1000", "workload_created,999")).unwrap();
        assert!(totals(&run, &Roots::Workload(10)).is_err(), "cargo 10 was created at 1000, not 999");
    }

    #[test]
    fn a_failed_workload_or_an_unfinished_sampler_is_flagged() {
        assert!(flags(&parse(CREATED).unwrap()).is_empty());
        let failed = flags(&parse(&CREATED.replace("workload_exit,0", "workload_exit,1")).unwrap());
        assert!(failed.iter().any(|f| f.contains("exit")), "{:?}", failed);
        let cut = flags(&parse(&CREATED.replace("M,3.1,done,3.1
", "")).unwrap());
        assert!(cut.iter().any(|f| f.contains("done")), "{:?}", cut);
        let gone = flags(&parse(&CREATED.replace("M,2.6,workload_exit,0", "M,2.0,ready_gone,2.0
M,2.6,workload_exit,0")).unwrap());
        assert!(gone.iter().any(|f| f.contains("trace")), "{:?}", gone);
    }

    #[test]
    fn an_unknown_order_of_trace_end_and_workload_exit_is_noted_not_refused() {
        let text = CREATED.replace("M,2.6,workload_exit,0", "M,2.0,ready_gone_order_unknown,2.0
M,2.6,workload_exit,0");
        let run = parse(&text).unwrap();
        assert!(flags(&run).is_empty(), "{:?}", flags(&run));
        let n = notes(&run);
        assert!(n.iter().any(|x| x.contains("order") && x.contains("2.0")), "{:?}", n);
    }

    #[test]
    fn the_workload_root_is_the_instance_the_sampler_created() {
        let run = parse(REUSE).unwrap();
        assert!(totals(&run, &Roots::Workload(40)).is_err(), "codex was not created by the sampler");
    }
}
