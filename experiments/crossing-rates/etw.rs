//! The trace part of crossings: reads the text dump that `xperf -i x.etl -o
//! x.csv` writes and counts, per measured process tree and for the whole
//! machine, the events that mark a crossing. Column positions are taken
//! from the dump's own header and checked; a layout the code does not
//! expect is refused, not guessed.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use crate::profile::Profile;

/// The event groups that are counted, with the dump's event names.
pub const GROUPS: [(&str, &[&str]); 12] = [
    ("system calls", &["SysCallEnter", "SysClEnter"]),
    ("file requests (unvalidated list)", &[]), // FileIo* named in FILE_REQUESTS
    ("disk I/O", &["DiskRead", "DiskWrite", "DiskFlush"]),
    ("virtual memory", &["VirtualAlloc", "VirtualFree", "MapFile", "UnmapFile"]),
    ("processes and threads started", &["P-Start", "T-Start"]),
    // Calibrated by gcal-1 (2026-12-19; RTX 3070 Ti, NVIDIA 621.47, hardware
    // GPU scheduling on, a FIFO Vulkan swapchain in a window): one Present per
    // vkQueuePresentKHR; one QueuePacket start per vkQueueSubmit call (not per
    // command buffer) plus about PRESENT_PATH_PACKETS per present; one
    // SignalSynchronizationObjectFromCpu per host signal. The VidSchi
    // CPU-signal kind was counted here before; it also rises for
    // semaphore-free submits, so it double-counted them.
    ("DxgKrnl QueuePacket start events", &["Microsoft-Windows-DxgKrnl/QueuePacket/win:Start"]),
    ("DxgKrnl Present events (frames)", &["Microsoft-Windows-DxgKrnl/Present/win:Info"]),
    ("DxgKrnl host signals", &["Microsoft-Windows-DxgKrnl/SignalSynchronizationObjectFromCpu/win:Info"]),
    ("DxgKrnl profiler entries (nested)", &["Microsoft-Windows-DxgKrnl/Profiler/win:Start"]),
    ("file handle cleanup and close", &[]),
    ("file name and rundown records", &[]),
    ("file events, unclassified", &[]),
];
pub const FILE_REQ: usize = 1;
pub const FILE_LIFECYCLE: usize = 9;
pub const FILE_RECORDS: usize = 10;
pub const FILE_OTHER: usize = 11;

/// File events, by the name after "FileIo". Requests: an operation a
/// caller asks for (Microsoft's FileIo event types Create, Read, Write,
/// SetInfo, QueryInfo, DirEnum, DirNotify, Flush, FSControl, Delete, Rename
/// and the path forms). Not yet validated against a known call sequence.
pub const FILE_REQUESTS: [&str; 14] = ["Create", "Read", "Write", "SetInfo", "QueryInfo", "DirEnum", "DirNotify", "Flush", "FSCTL", "Delete", "Rename", "DeletePath", "RenamePath", "SetLinkPath"];
/// Cleanup (the last handle closed) and Close (the file object freed):
/// consequences of a handle's end, not one request each.
pub const FILE_LIFECYCLE_OPS: [&str; 2] = ["Cleanup", "Close"];
/// Name and rundown records: they describe files, they are not operations.
pub const FILE_RECORD_OPS: [&str; 4] = ["Name", "FileCreate", "FileDelete", "FileRundown"];

/// QueuePacket starts per Present beyond the application's vkQueueSubmit
/// calls: in gcal-1's five present phases, (QueuePacket starts - submits) per
/// frame, baseline subtracted, is 16.87-16.97. Valid for that driver,
/// scheduling mode and present mode only.
pub const PRESENT_PATH_PACKETS: f64 = 16.9;

/// The application's vkQueueSubmit calls, estimated from QueuePacket starts
/// by removing the present path's packets; never below zero.
pub fn gpu_submits_estimate(queue_packets: u64, presents: u64) -> u64 {
    (queue_packets as f64 - PRESENT_PATH_PACKETS * presents as f64).round().max(0.0) as u64
}

pub fn group_of(event: &str) -> Option<usize> {
    if let Some(op) = event.strip_prefix("FileIo") {
        return match op {
            "OpEnd" => None, // the completion of a request already counted
            _ if FILE_REQUESTS.contains(&op) => Some(FILE_REQ),
            _ if FILE_LIFECYCLE_OPS.contains(&op) => Some(FILE_LIFECYCLE),
            _ if FILE_RECORD_OPS.contains(&op) => Some(FILE_RECORDS),
            _ => Some(FILE_OTHER),
        };
    }
    GROUPS.iter().position(|(_, names)| names.contains(&event))
}

pub fn is_file_group(g: usize) -> bool {
    matches!(g, FILE_REQ | FILE_LIFECYCLE | FILE_RECORDS | FILE_OTHER)
}

/// "name.exe (1234)" -> (name, pid).
pub fn proc_field(f: &str) -> Option<(String, u64)> {
    let f = f.trim();
    let open = f.rfind('(')?;
    let close = f.rfind(')')?;
    if close < open {
        return None;
    }
    let pid = f[open + 1..close].trim().parse().ok()?;
    Some((f[..open].trim().to_string(), pid))
}

#[derive(Default, Debug)]
pub struct Header {
    /// event name -> column names; events listed more than once (several
    /// versions) keep every layout.
    pub layouts: BTreeMap<String, Vec<Vec<String>>>,
}

impl Header {
    /// The column index of `col` for `event`, which must be the same in
    /// every layout of that event.
    pub fn index(&self, event: &str, col: &str) -> Result<Option<usize>, String> {
        let Some(ls) = self.layouts.get(event) else { return Ok(None) };
        let idx: BTreeSet<Option<usize>> = ls.iter().map(|l| l.iter().position(|c| c == col)).collect();
        match idx.len() {
            1 => Ok(*idx.iter().next().unwrap()),
            _ => Err(format!("column '{}' of {} sits at different positions in its layouts", col, event)),
        }
    }
}

/// One process. Windows reuses pids, so a pid is not an identity: every
/// P-Start (and every process in the start rundown) is a new instance, and
/// each event goes to the instance that holds its pid at the event's time.
/// A P-End releases the pid: later events of it, until a new start, go to
/// an instance of their own that records which process had ended
/// (`after_end_of`) and is never part of a tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inst {
    pub pid: u64,
    pub name: String,
    /// The creator instance: for a P-Start, the instance that held the
    /// parent pid at that moment and had not ended. For a process in the
    /// start rundown, none: the dump gives no creation times, so a creator
    /// cannot be told from a later process that reused its pid.
    pub parent: Option<usize>,
    pub rundown: bool,
    pub ended: bool,
    /// The parent pid as the start event gave it.
    pub ppid: u64,
    /// Trace times of its P-Start and P-End, when they are in the trace.
    pub start_us: Option<u64>,
    pub end_us: Option<u64>,
    /// For an instance made for events of a pid after its process ended:
    /// the ended instance. Such events are never attributed to it.
    pub after_end_of: Option<usize>,
}

#[derive(Default, Debug)]
pub struct Counts {
    pub first_us: Option<u64>,
    pub last_us: u64,
    /// Every process instance; events are keyed by its index. Events of a
    /// pid with no start or rundown event get an instance of their own.
    pub insts: Vec<Inst>,
    /// pid -> the instance that holds it now (while reading).
    current: BTreeMap<u64, usize>,
    /// pid -> the last instance with that pid that ended.
    ended_last: BTreeMap<u64, usize>,
    /// (group, instance) -> events.
    pub by_inst: BTreeMap<(usize, usize), u64>,
    /// file operation name -> instance -> events
    pub file_ops: BTreeMap<String, BTreeMap<usize, u64>>,
    /// instance -> switches in; instance -> switches in from another,
    /// non-idle process
    pub cswitch_in: BTreeMap<usize, u64>,
    pub cswitch_cross: BTreeMap<usize, u64>,
    /// DxgKrnl profiler function id -> instance -> entries
    pub dxg_functions: BTreeMap<String, BTreeMap<usize, u64>>,
    /// Every DxgKrnl event kind (the name after the provider prefix) ->
    /// instance -> events, grouped or not. A kind whose layout has no
    /// process column (or puts it at different positions) is counted under
    /// the "(no process)" instance and named in `dxg_unattributed`. For the
    /// GPU calibration; the grouped counts above are unchanged by it.
    pub dxg_kinds: BTreeMap<String, BTreeMap<usize, u64>>,
    pub dxg_unattributed: BTreeSet<String>,
    /// kernel module of the system-call service ("ntoskrnl.exe",
    /// "win32k.sys") -> instance -> calls; without symbols the dump names
    /// only the module.
    pub syscall_module: BTreeMap<String, BTreeMap<usize, u64>>,
    pub events: u64,
    stack_events: u64,
    pub unknown_events: u64,
    pub malformed_rows: u64,
    /// ended instance -> events of its pid after its P-End, before a new
    /// start; not attributed to it.
    pub after_end: BTreeMap<usize, u64>,
    /// Processes of the start rundown whose creator is left unresolved.
    pub rundown_unresolved: u64,
    /// instance -> microseconds its threads spent on a CPU, from each
    /// thread's switch-in to its next switch-out (a thread runs on one CPU
    /// at a time, so no CPU column is needed). A thread still on a CPU at
    /// the last event is counted up to that event.
    pub oncpu_us: BTreeMap<usize, u64>,
    /// Whether the CSwitch layout has `New TID` and `Old TID`.
    pub oncpu_available: bool,
    /// Switch-outs of a thread with no switch-in in the trace (it ran from
    /// before the start): their time before the first event is not counted.
    pub oncpu_out_without_in: u64,
    /// Switch-ins of a thread already switched in without a switch-out
    /// between: the earlier interval is dropped, not counted.
    pub oncpu_in_twice: u64,
    /// Threads still on a CPU at the last event, counted up to it.
    pub oncpu_open_at_end: u64,
    /// tid -> (instance, switch-in time) while the thread is on a CPU.
    running: BTreeMap<u64, (usize, u64)>,
}

impl Counts {
    fn process_start(&mut self, name: &str, pid: u64, ppid: u64, ts: u64, rundown: bool) {
        if pid == 0 || (rundown && self.current.get(&pid).is_some_and(|&k| self.insts[k].rundown)) {
            return;
        }
        // A start names the current holder of the creator pid. Rundown gives
        // no creation time with which to resolve that pid.
        let parent = if rundown {
            if ppid != 0 { self.rundown_unresolved += 1; }
            None
        } else {
            self.current.get(&ppid).copied().filter(|&k| !self.insts[k].ended && self.insts[k].after_end_of.is_none())
        };
        self.insts.push(Inst { pid, name: name.into(), parent, rundown, ppid, start_us: (!rundown).then_some(ts), ..Default::default() });
        self.current.insert(pid, self.insts.len() - 1);
    }

    /// The instance holding `pid` now; one is made if the pid has not been
    /// seen in a start or rundown event.
    fn inst_of(&mut self, pid: u64, name: &str) -> usize {
        if let Some(&k) = self.current.get(&pid) {
            return k;
        }
        let after_end_of = self.ended_last.get(&pid).copied();
        self.insts.push(Inst { pid, name: name.to_string(), after_end_of, ..Default::default() });
        self.current.insert(pid, self.insts.len() - 1);
        self.insts.len() - 1
    }

    pub(crate) fn current_instance(&self, pid: u64) -> Option<usize> {
        self.current.get(&pid).copied()
    }
}

pub(crate) fn get<'a>(fields: &[&'a str], i: Option<usize>) -> Option<&'a str> {
    i.and_then(|i| fields.get(i)).map(|v| v.trim()).filter(|v| !v.is_empty())
}

#[derive(Default)]
struct Columns {
    time: usize,
    process: Option<usize>,
    parent: Option<usize>,
    thread: Option<usize>,
    new_process: Option<usize>,
    old_process: Option<usize>,
    new_tid: Option<usize>,
    old_tid: Option<usize>,
    function: Option<usize>,
    group: Option<usize>,
    /// For DxgKrnl events: the process column, if every layout has it at
    /// one position. Kept apart from `process`, so that the per-kind record
    /// changes neither the grouped counts nor the malformed-row count.
    dxg_process: Option<usize>,
}

/// The provider prefix of DxgKrnl event names in the dump.
pub const DXG_PREFIX: &str = "Microsoft-Windows-DxgKrnl/";

fn uses_process(event: &str, group: Option<usize>) -> bool {
    group.is_some() || matches!(event, "P-DCStart" | "P-End" | "T-DCStart")
}

impl Columns {
    fn for_event(header: &Header, event: &str) -> Result<Self, String> {
        let require = |name| header.index(event, name)?.ok_or_else(|| format!("{} has no '{}' column", event, name));
        let group = group_of(event);
        let mut cols = Self { time: require("TimeStamp")?, group, ..Default::default() };
        if uses_process(event, group) {
            cols.process = Some(require("Process Name ( PID)")?);
        }
        match event {
            "P-Start" | "P-DCStart" => cols.parent = Some(require("ParentPID")?),
            "T-Start" | "T-DCStart" => cols.thread = Some(require("ThreadID")?),
            "CSwitch" => {
                cols.new_process = Some(require("New Process Name ( PID)")?);
                cols.old_process = Some(require("Old Process Name ( PID)")?);
                // Optional: without them only the scheduled CPU time is unavailable.
                cols.new_tid = header.index(event, "New TID")?;
                cols.old_tid = header.index(event, "Old TID")?;
            }
            "SysCallEnter" => cols.function = Some(require("Image!Function")?),
            "Microsoft-Windows-DxgKrnl/Profiler/win:Start" => cols.function = Some(require("Function")?),
            _ => {}
        }
        if event.starts_with(DXG_PREFIX) {
            cols.dxg_process = header.index(event, "Process Name ( PID)").ok().flatten();
        }
        Ok(cols)
    }
}

#[cfg(test)]
pub fn read<R: BufRead>(input: R) -> Result<(Header, Counts), String> {
    read_observed(input, &mut Profile::default())
}

pub fn read_observed<R: BufRead>(input: R, profile: &mut Profile) -> Result<(Header, Counts), String> {
    let mut header = Header::default();
    // xperf writes the dump in the system's ANSI code page, not UTF-8; the
    // fields used here are ASCII, so lines are decoded lossily.
    let mut lines = input.split(b'\n').map(|l| l.map(|b| String::from_utf8_lossy(&b).into_owned()));
    let mut in_header = false;
    for line in lines.by_ref() {
        let line = line.map_err(|e| format!("cannot read the dump: {}", e))?;
        let t = line.trim();
        if t == "BeginHeader" {
            in_header = true;
            continue;
        }
        if t == "EndHeader" {
            break;
        }
        if in_header {
            let cols: Vec<String> = t.split(',').map(|c| c.trim().to_string()).collect();
            if let Some(name) = cols.first() {
                header.layouts.entry(name.clone()).or_default().push(cols);
            }
        }
    }
    if header.layouts.is_empty() {
        return Err("no header in the dump".into());
    }
    // Validate the columns once per event name. Only layouts used by records
    // in this dump affect the result.
    let layouts: BTreeMap<_, _> = header.layouts.keys()
        .map(|name| (name.as_str(), Columns::for_event(&header, name))).collect();
    let undecoded = Columns { time: 1, ..Default::default() };
    let mut c = Counts::default();
    profile.header(&header);
    c.oncpu_available = matches!(layouts.get("CSwitch"), Some(Ok(cols)) if cols.new_tid.is_some() && cols.old_tid.is_some());
    for line in lines {
        let line = line.map_err(|e| format!("cannot read the dump: {}", e))?;
        if line.trim().is_empty() { continue; }
        let f: Vec<&str> = line.split(',').collect();
        let ev = f[0].trim();
        profile.raw(&c, ev, &f);
        let cols = match layouts.get(ev) {
            Some(Ok(cols)) => cols,
            // A profile or image layout the header describes wrongly is
            // refused in the profile report; rows it does not describe at
            // all stay undecoded.
            Some(Err(_)) if crate::profile::is_optional_event(ev) => {
                c.malformed_rows += 1;
                continue;
            }
            Some(Err(error)) => return Err(error.clone()),
            None if ev == "CSwitch" || uses_process(ev, group_of(ev)) =>
                return Err(format!("{} has no 'TimeStamp' column (no event layout)", ev)),
            // Undecoded records may have no layout. Only their timestamp is used.
            None => &undecoded,
        };
        let Some(ts) = get(&f, Some(cols.time)).and_then(|v| v.parse::<u64>().ok()) else {
            c.malformed_rows += 1;
            continue;
        };
        c.events += 1;
        c.stack_events += u64::from(ev == "Stack");
        if c.first_us.is_none() {
            c.first_us = Some(ts);
        }
        c.last_us = c.last_us.max(ts);
        let process = get(&f, cols.process).and_then(proc_field);
        let parent = get(&f, cols.parent).and_then(|v| v.parse::<u64>().ok());
        let function = get(&f, cols.function);
        let mut malformed = ev.is_empty() || (cols.process.is_some() && process.is_none())
            || (cols.parent.is_some() && parent.is_none())
            || (cols.thread.is_some() && get(&f, cols.thread).and_then(|v| v.parse::<u64>().ok()).is_none())
            || (cols.function.is_some() && function.is_none());
        match ev {
            "P-Start" | "P-DCStart" => {
                if let (Some((name, pid)), Some(ppid)) = (&process, parent) {
                    c.process_start(name, *pid, ppid, ts, ev == "P-DCStart");
                    if ev == "P-Start" && *pid != 0 {
                        profile.process_start(c.insts.len() - 1, &f);
                    }
                }
            }
            "P-End" => {
                if let Some((_, pid)) = &process {
                    if let Some(k) = c.current.remove(pid) {
                        c.insts[k].ended = true;
                        c.insts[k].end_us = Some(ts);
                        c.ended_last.insert(*pid, k);
                    }
                }
            }
            "CSwitch" => {
                if let (Some((nn, new)), Some((_, old))) = (get(&f, cols.new_process).and_then(proc_field), get(&f, cols.old_process).and_then(proc_field)) {
                    let k = c.inst_of(new, &nn);
                    *c.cswitch_in.entry(k).or_insert(0) += 1;
                    if new != old && old != 0 && new != 0 {
                        *c.cswitch_cross.entry(k).or_insert(0) += 1;
                    }
                    profile.switch_count(ts, new != 0, new != old && old != 0 && new != 0);
                    if c.oncpu_available {
                        let tid = |i| get(&f, i).and_then(|v| v.parse::<u64>().ok());
                        match (tid(cols.old_tid), tid(cols.new_tid)) {
                            (Some(ot), Some(nt)) => {
                                profile.switch(&c, &f, ts, (old, ot), (new, k, nt));
                                // The idle threads (pid 0) share tid 0 across CPUs: skipped.
                                if old != 0 {
                                    match c.running.remove(&ot) {
                                        Some((kk, t_in)) => {
                                            *c.oncpu_us.entry(kk).or_insert(0) += ts.saturating_sub(t_in);
                                            profile.cpu(kk, t_in, ts);
                                        }
                                        None => c.oncpu_out_without_in += 1,
                                    }
                                }
                                if new != 0 && c.running.insert(nt, (k, ts)).is_some() {
                                    c.oncpu_in_twice += 1;
                                }
                            }
                            _ => malformed = true,
                        }
                    }
                } else {
                    malformed = true;
                }
            }
            _ => {}
        }
        c.malformed_rows += u64::from(malformed);
        if let Some(g) = cols.group {
            let k = match process {
                Some((name, pid)) => c.inst_of(pid, &name),
                None => c.inst_of(u64::MAX, "(no process)"),
            };
            *c.by_inst.entry((g, k)).or_insert(0) += 1;
            profile.group(g, k, ts, ev, function);
            if let Some(e) = c.insts[k].after_end_of {
                *c.after_end.entry(e).or_insert(0) += 1;
            }
            if is_file_group(g) {
                *c.file_ops.entry(ev.trim_start_matches("FileIo").to_string()).or_default().entry(k).or_insert(0) += 1;
            }
            if ev == "SysCallEnter" {
                let m = function.unwrap_or("?").split('!').next().unwrap_or("?").to_string();
                *c.syscall_module.entry(m).or_default().entry(k).or_insert(0) += 1;
            }
            if ev == "Microsoft-Windows-DxgKrnl/Profiler/win:Start" {
                let id = function.unwrap_or("?").to_string();
                *c.dxg_functions.entry(id).or_default().entry(k).or_insert(0) += 1;
            }
        } else if ev.starts_with("UnknownEvent") || ev.starts_with("InvalidEvent") {
            c.unknown_events += 1;
        }
        if let Some(kind) = ev.strip_prefix(DXG_PREFIX) {
            let k = match get(&f, cols.dxg_process).and_then(proc_field) {
                Some((name, pid)) => c.inst_of(pid, &name),
                None => {
                    c.dxg_unattributed.insert(kind.to_string());
                    c.inst_of(u64::MAX, "(no process)")
                }
            };
            *c.dxg_kinds.entry(kind.to_string()).or_default().entry(k).or_insert(0) += 1;
        }
    }
    for (_, (k, t_in)) in std::mem::take(&mut c.running) {
        *c.oncpu_us.entry(k).or_insert(0) += c.last_us.saturating_sub(t_in);
        profile.cpu(k, t_in, c.last_us);
        c.oncpu_open_at_end += 1;
    }
    profile.finish();
    Ok((header, c))
}

/// Every DxgKrnl event kind with its count in `set` (the whole machine for
/// None), by name; kinds with no event in `set` are left out.
pub fn dxg_kind_counts(c: &Counts, set: Option<&BTreeSet<usize>>) -> Vec<(String, u64)> {
    c.dxg_kinds.iter()
        .map(|(kind, per)| (kind.clone(), sum(per, &|p| set.map_or(true, |s| s.contains(&p)))))
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// The `--dxg-kinds` report: every DxgKrnl kind in the tree (or the whole
/// machine), with the machine's count beside it, and the kinds counted
/// without a process.
pub fn dxg_kind_lines(c: &Counts, set: Option<&BTreeSet<usize>>) -> Vec<String> {
    let machine: BTreeMap<String, u64> = dxg_kind_counts(c, None).into_iter().collect();
    let mut lines = vec![format!("DxgKrnl events by kind ({}; whole machine beside it):", if set.is_some() { "tree" } else { "whole machine" })];
    for (kind, n) in dxg_kind_counts(c, set) {
        lines.push(format!("  {:<60} {:>10} {:>12}", kind, n, machine.get(&kind).copied().unwrap_or(0)));
    }
    if !c.dxg_unattributed.is_empty() {
        lines.push(format!("  kinds counted without a process (machine only): {}", c.dxg_unattributed.iter().cloned().collect::<Vec<_>>().join(", ")));
    }
    lines
}

/// Microseconds the instances in `set` spent on a CPU (scheduled CPU time
/// from context switches), or None if the dump has no thread ids.
pub fn oncpu_us(c: &Counts, set: &BTreeSet<usize>) -> Option<u64> {
    c.oncpu_available.then(|| sum(&c.oncpu_us, &|p| set.contains(&p)))
}

/// Every instance whose creator chain reaches a root instance.
pub fn tree(c: &Counts, roots: &BTreeSet<usize>) -> BTreeSet<usize> {
    let mut set = roots.clone();
    loop {
        let before = set.len();
        for (k, i) in c.insts.iter().enumerate() {
            if i.parent.is_some_and(|p| set.contains(&p)) {
                set.insert(k);
            }
        }
        if set.len() == before {
            return set;
        }
    }
}

pub fn roots_by_name(c: &Counts, name: &str) -> BTreeSet<usize> {
    let want = name.to_lowercase();
    c.insts.iter().enumerate().filter(|(_, i)| i.after_end_of.is_none() && i.name.to_lowercase() == want).map(|(k, _)| k).collect()
}

/// The one instance started in the trace (a P-Start, not a rundown) with
/// this pid and this parent pid. None or more than one is an error.
pub fn root_by_start(c: &Counts, pid: u64, ppid: u64) -> Result<usize, String> {
    let found: Vec<usize> = c.insts.iter().enumerate().filter(|(_, i)| i.start_us.is_some() && i.pid == pid && i.ppid == ppid).map(|(k, _)| k).collect();
    match found.as_slice() {
        [k] => Ok(*k),
        [] => Err(format!("no start of pid {} by pid {} in the trace", pid, ppid)),
        _ => Err(format!("{} starts of pid {} by pid {} in the trace: ambiguous", found.len(), pid, ppid)),
    }
}

fn sum(m: &BTreeMap<usize, u64>, keep: &dyn Fn(usize) -> bool) -> u64 {
    m.iter().filter(|(p, _)| keep(**p)).map(|(_, v)| *v).sum()
}

/// The `n` image names with the most system calls (or, when none were
/// traced, the most file requests and GPU events), all processes of a name
/// summed. This prints image names of processes outside any measured tree.
pub fn report_top(c: &Counts, n: usize) {
    let secs = (c.last_us - c.first_us.unwrap_or(0)) as f64 / 1e6;
    let mut by_name: BTreeMap<String, (BTreeSet<usize>, [u64; 12], u64)> = BTreeMap::new();
    let name_of = |k: usize| c.insts[k].name.clone();
    for ((g, p), v) in &c.by_inst {
        let e = by_name.entry(name_of(*p)).or_default();
        e.0.insert(*p);
        e.1[*g] += v;
    }
    for (p, v) in c.syscall_module.get("win32k.sys").into_iter().flatten() {
        by_name.entry(name_of(*p)).or_default().2 += v;
    }
    let traced = c.by_inst.keys().any(|(g, _)| *g == 0);
    let key = |a: &[u64; 12]| if traced { a[0] } else { a[FILE_REQ] + a[5] + a[6] + a[7] };
    let mut rows: Vec<(&String, &(BTreeSet<usize>, [u64; 12], u64))> = by_name.iter().collect();
    rows.sort_by(|a, b| key(&b.1 .1).cmp(&key(&a.1 .1)));
    println!("top {} image names by {} (all processes of a name summed; per second of the trace):", n, if traced { "system calls" } else { "file requests + DxgKrnl events" });
    println!("{:<28} {:>5} {:>10} {:>7} {:>9} {:>9} {:>9}", "image", "procs", "syscalls", "win32k", "file req", "queue pk", "presents");
    for (name, (pids, a, w32)) in rows.iter().take(n) {
        let w = if a[0] > 0 { format!("{:.0} %", 100.0 * *w32 as f64 / a[0] as f64) } else { "-".into() };
        let sc = if traced { format!("{:.0}", a[0] as f64 / secs) } else { "-".into() };
        println!("{:<28} {:>5} {:>10} {:>7} {:>9.0} {:>9.0} {:>9.0}", name, pids.len(), sc, w, a[FILE_REQ] as f64 / secs, a[5] as f64 / secs, a[6] as f64 / secs);
    }
}

// Counts include every selected descendant. An unobserved end extends the
// tree interval to the last trace event, even when the root has already exited.
fn tree_interval(c: &Counts, set: &BTreeSet<usize>, root: Option<usize>) -> (u64, u64, &'static str) {
    let Some(start) = root.and_then(|k| c.insts[k].start_us) else {
        return (c.first_us.unwrap_or(0), c.last_us, "trace span for named roots");
    };
    let mut last_end = start;
    for &k in set {
        let Some(end) = c.insts[k].end_us else {
            return (start, c.last_us, "root start to trace end (tree has an unobserved end)");
        };
        last_end = last_end.max(end);
    }
    (start, last_end, "root start to last tree end")
}

// Whether the root's start and end are both in the trace: only then is the
// whole workload traced (the build-trace plan's condition, README).
fn root_line(c: &Counts, root: usize) -> String {
    let t0 = c.first_us.unwrap_or(0);
    let rel = |us: u64| us.saturating_sub(t0) as f64 / 1e6;
    let r = &c.insts[root];
    match (r.start_us, r.end_us) {
        (Some(s), Some(e)) => format!("root {}: P-Start {:.2} s, P-End {:.2} s into the trace: the whole workload is traced", r.name, rel(s), rel(e)),
        (Some(s), None) => format!("root {}: P-Start {:.2} s into the trace, no P-End: only part of the workload is traced", r.name, rel(s)),
        _ => format!("root {}: not started in the trace (a rundown process): the workload's start is not traced", r.name),
    }
}

/// Machine rates cover the full trace, including pre- and post-roll.
pub fn report(c: &Counts, set: Option<&BTreeSet<usize>>, root: Option<usize>, syscall_ns: &[(&str, f64)], round_trip_ns: &[(&str, f64)]) {
    report_to(c, set, root, syscall_ns, round_trip_ns, |line| println!("{line}"));
}

pub(crate) fn report_to(c: &Counts, set: Option<&BTreeSet<usize>>, root: Option<usize>, syscall_ns: &[(&str, f64)], round_trip_ns: &[(&str, f64)], mut emit: impl FnMut(String)) {
    // The full legacy report can be captured by the fixture without a subprocess.
    macro_rules! println {
        () => { emit(String::new()) };
        ($($args:tt)*) => { emit(format!($($args)*)) };
    }
    let t0 = c.first_us.unwrap_or(0);
    let secs = (c.last_us - t0) as f64 / 1e6;
    let rel = |us: u64| (us - t0) as f64 / 1e6;
    let in_tree = |p: usize| set.map_or(false, |s| s.contains(&p));
    let all = |_p: usize| true;
    let idle = |p: usize| c.insts[p].pid != 0;
    println!("trace: {:.2} s from first to last event (the machine-rate denominator), {} events, {} not decoded by xperf", secs, c.events, c.unknown_events);
    if c.stack_events > 0 {
        println!("headline event count and span include {} Stack frame rows", c.stack_events);
    }
    println!("malformed event rows: {}", c.malformed_rows);
    let mut tree_secs = secs;
    if let Some(s) = set {
        let (start, end, label) = tree_interval(c, s, root);
        tree_secs = (end - start) as f64 / 1e6;
        let mut names: BTreeMap<&str, usize> = BTreeMap::new();
        for &p in s {
            *names.entry(c.insts[p].name.as_str()).or_insert(0) += 1;
        }
        println!("measured tree: {} processes ({})", s.len(), names.iter().map(|(n, k)| format!("{} x{}", n, k)).collect::<Vec<_>>().join(", "));
        if let Some(r) = root { println!("{}", root_line(c, r)); }
        println!("tree rates per second of: {}, {:.2}-{:.2} s into the trace ({:.2} s)", label, rel(start), rel(end), tree_secs);
        let after: u64 = c.after_end.iter().filter(|(k, _)| s.contains(k)).map(|(_, v)| *v).sum();
        let ended = s.iter().filter(|&&k| c.insts[k].end_us.is_some()).count();
        println!("tree processes with a P-End in the trace: {} of {}; events of their pids after their end, not attributed: {}", ended, s.len(), after);
    }
    let no_proc = c.insts.iter().position(|i| i.pid == u64::MAX).map_or(0, |k| c.by_inst.iter().filter(|((_, p), _)| *p == k).map(|(_, v)| *v).sum::<u64>());
    let after_all: u64 = c.after_end.values().sum();
    println!("whole machine: {} rundown processes with an unresolved creator; {} counted events after their process ended; {} counted events without a process", c.rundown_unresolved, after_all, no_proc);
    let tree_g = |g: usize| c.by_inst.iter().filter(|((gg, p), _)| *gg == g && in_tree(*p)).map(|(_, v)| *v).sum::<u64>();
    let all_g = |g: usize| c.by_inst.iter().filter(|((gg, _), _)| *gg == g).map(|(_, v)| *v).sum::<u64>();
    println!();
    println!("{:<40} {:>12} {:>10} {:>14} {:>10}", "events", "tree", "tree /s", "whole machine", "machine /s");
    let row = |emit: &mut dyn FnMut(String), name: &str, t: u64, a: u64| {
        let ts = if set.is_some() { format!("{:>12} {:>10.0}", t, t as f64 / tree_secs) } else { format!("{:>12} {:>10}", "-", "-") };
        emit(format!("{:<40} {} {:>14} {:>10.0}", name, ts, a, a as f64 / secs));
    };
    row(&mut emit, "context switches in (observation)", sum(&c.cswitch_in, &in_tree), sum(&c.cswitch_in, &idle));
    row(&mut emit, "  of them from another process", sum(&c.cswitch_cross, &in_tree), sum(&c.cswitch_cross, &all));
    let tree_cpu_s = set.and_then(|s| oncpu_us(c, s)).map(|us| us as f64 / 1e6);
    if c.oncpu_available {
        let machine = sum(&c.oncpu_us, &idle) as f64 / 1e6;
        let tree = tree_cpu_s.map_or("-".to_string(), |t| format!("{:.2} s ({:.2} cores over the tree interval)", t, t / tree_secs));
        println!("scheduled CPU time from context switches (each thread's switch-in to its switch-out): tree {}; whole machine, idle excluded, {:.2} s", tree, machine);
        println!("  switch-outs without a switch-in in the trace (ran from before it; time before the first event not counted): {}; second switch-ins without a switch-out (earlier interval dropped): {}; threads on a CPU at the last event (counted up to it): {}", c.oncpu_out_without_in, c.oncpu_in_twice, c.oncpu_open_at_end);
    } else {
        println!("scheduled CPU time from context switches: unavailable (the CSwitch layout has no New TID and Old TID)");
    }
    let traced = c.by_inst.keys().any(|(g, _)| *g == 0);
    for (g, (name, _)) in GROUPS.iter().enumerate() {
        if g == 0 && !traced {
            println!("{:<40} {:>12}", name, "not traced");
            continue;
        }
        row(&mut emit, name, tree_g(g), all_g(g));
        if is_file_group(g) {
            let mut ops: Vec<(&String, u64, u64)> = c.file_ops.iter().filter(|(op, _)| group_of(&format!("FileIo{}", op)) == Some(g)).map(|(op, m)| (op, sum(m, &in_tree), sum(m, &all))).collect();
            ops.sort_by(|a, b| b.2.cmp(&a.2));
            for (op, t, a) in ops {
                row(&mut emit, &format!("  {}", op), t, a);
            }
        }
    }
    for (m, per) in &c.syscall_module {
        row(&mut emit, &format!("  system calls into {}", m), sum(per, &in_tree), sum(per, &all));
    }
    let pick = |g: usize| if set.is_some() { tree_g(g) } else { all_g(g) };
    let (scope, den) = if set.is_some() { ("tree", tree_secs) } else { ("whole machine", secs) };
    println!();
    println!("illustrative prices ({}; each event priced as one crossing at the boundary probe's bare-metal means; not a model of a service):", scope);
    let classes: [(&str, u64, bool); 4] = [
        ("system call entries", pick(0), true),
        ("file requests (unvalidated list)", pick(FILE_REQ), false),
        ("file cleanup and close", pick(FILE_LIFECYCLE), false),
        ("GPU submits (est.), presents, signals", gpu_submits_estimate(pick(5), pick(6)) + pick(6) + pick(7), false),
    ];
    for (name, n, is_sc) in classes {
        if is_sc && !traced {
            println!("  {:<40} not traced: price unavailable", name);
            continue;
        }
        let costs = if is_sc { syscall_ns } else { round_trip_ns };
        let what = if is_sc { "system call" } else { "round trip" };
        let parts: Vec<String> = costs.iter().map(|(lbl, ns)| {
            let of_cpu = tree_cpu_s.filter(|t| *t > 0.0).map_or(String::new(), |t| format!(", {:.3} % of the tree's scheduled CPU", 100.0 * n as f64 * ns * 1e-9 / t));
            format!("{} {:.1} ns: {:.3} % of a core{}", lbl, ns, 100.0 * n as f64 * ns * 1e-9 / den, of_cpu)
        }).collect();
        println!("  {:<40} {} ({:.0}/s) x {}: {}", name, n, n as f64 / den, what, parts.join(" | "));
    }
    println!("  GPU submits estimated as QueuePacket starts minus {:.1} per Present (gcal-1: RTX 3070 Ti, NVIDIA 621.47, hardware GPU scheduling on, a FIFO Vulkan swapchain in a window); another driver, scheduling or present mode needs its own calibration", PRESENT_PATH_PACKETS);
    let presents = pick(6);
    if presents > 0 {
        let p = presents as f64;
        let sc_per = if traced { format!("{:.1}", pick(0) as f64 / p) } else { "(not traced)".to_string() };
        println!("per frame ({} Present events, {:.1}/s; one per vkQueuePresentKHR in gcal-1): {} system calls, {:.1} QueuePacket events, {:.1} GPU submits (est.), {:.1} host signals, {:.1} file requests", presents, p / den, sc_per, pick(5) as f64 / p, gpu_submits_estimate(pick(5), presents) as f64 / p, pick(7) as f64 / p, pick(FILE_REQ) as f64 / p);
    }
    if let Some(s) = set {
        let mut fns: Vec<(&String, u64)> = c.dxg_functions.iter().map(|(f, m)| (f, sum(m, &|p| s.contains(&p)))).filter(|x| x.1 > 0).collect();
        fns.sort_by(|a, b| b.1.cmp(&a.1));
        if !fns.is_empty() {
            println!("DxgKrnl profiler function ids in the tree (unnamed in the dump): {}", fns.iter().take(8).map(|(f, n)| format!("{} x{}", f, n)).collect::<Vec<_>>().join(", "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = "\
BeginHeader
P-DCStart,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
P-Start,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
T-DCStart,  TimeStamp,     Process Name ( PID),   ThreadID, StackBase
CSwitch,  TimeStamp, New Process Name ( PID),    New TID, NPri, NQnt, TmSinceLast, WaitTime, Old Process Name ( PID),    Old TID
FileIoRead,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
FileIoOpEnd,  TimeStamp,     Process Name ( PID),   ThreadID
Microsoft-Windows-DxgKrnl/QueuePacket/win:Start,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
Microsoft-Windows-DxgKrnl/QueuePacket/win:Start,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext, SubmitSequence
Microsoft-Windows-DxgKrnl/Present/win:Info,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
Microsoft-Windows-DxgKrnl/Profiler/win:Start,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, Function
SysCallEnter,  TimeStamp,     Process Name ( PID),   ThreadID,        ServiceAddr,            Image!Function
SysCallExit,  TimeStamp,     Process Name ( PID),   ThreadID,     Status
EndHeader
P-DCStart, 10, game.exe (100), 4, 1
P-DCStart, 11, other.exe (200), 4, 1
P-Start, 20, helper.exe (101), 100, 1
T-DCStart, 21, game.exe (100), 7, 0
CSwitch, 30, game.exe (100), 7, 9, -1, 0, 0, other.exe (200), 8
CSwitch, 31, game.exe (100), 7, 9, -1, 0, 0, Idle (   0), 0
CSwitch, 32, other.exe (200), 8, 9, -1, 0, 0, game.exe (100), 7
FileIoRead, 40, helper.exe (101), 9, x (1)
FileIoRead, 41, other.exe (200), 8, x (1)
FileIoOpEnd, 42, helper.exe (101), 9
Microsoft-Windows-DxgKrnl/QueuePacket/win:Start, 50, game.exe (100), 7, 0, 0x1
Microsoft-Windows-DxgKrnl/QueuePacket/win:Start, 51, game.exe (100), 7, 0, 0x1, 5
Microsoft-Windows-DxgKrnl/Present/win:Info, 60, game.exe (100), 7, 0, 0x1
Microsoft-Windows-DxgKrnl/Profiler/win:Start, 70, game.exe (100), 7, 0, 4015
Microsoft-Windows-DxgKrnl/Profiler/win:Start, 71, Idle (   0), 0, 0, 4014
SysCallEnter, 80, game.exe (100), 7, 0xfffff80000000010, ntoskrnl.exe!\"Unknown\"
SysCallExit, 81, game.exe (100), 7, 0
SysCallEnter, 82, helper.exe (101), 9, 0xfffff80000000020, win32k.sys!\"Unknown\"
SysCallEnter, 83, other.exe (200), 8, 0xfffff80000000010, ntoskrnl.exe!\"Unknown\"
";

    #[test]
    fn default_report_stays_identical_for_the_existing_dump() {
        let (_, c) = read(DUMP.as_bytes()).unwrap();
        let mut lines = Vec::new();
        report_to(&c, None, None, &[], &[], |line| lines.push(line));
        let mut expected = vec![
            "trace: 0.00 s from first to last event (the machine-rate denominator), 19 events, 0 not decoded by xperf".into(),
            "malformed event rows: 0".into(),
            "whole machine: 2 rundown processes with an unresolved creator; 0 counted events after their process ended; 0 counted events without a process".into(),
            String::new(),
            format!("{:<40} {:>12} {:>10} {:>14} {:>10}", "events", "tree", "tree /s", "whole machine", "machine /s"),
        ];
        let row = |name, count, rate| format!("{:<40} {:>12} {:>10} {:>14} {:>10}", name, "-", "-", count, rate);
        expected.push(row("context switches in (observation)", 3, 41096));
        expected.push(row("  of them from another process", 2, 27397));
        expected.push("scheduled CPU time from context switches (each thread's switch-in to its switch-out): tree -; whole machine, idle excluded, 0.00 s".into());
        expected.push("  switch-outs without a switch-in in the trace (ran from before it; time before the first event not counted): 1; second switch-ins without a switch-out (earlier interval dropped): 1; threads on a CPU at the last event (counted up to it): 1".into());
        for (name, count, rate) in [
            ("system calls", 3, 41096), ("file requests (unvalidated list)", 2, 27397),
            ("  Read", 2, 27397), ("disk I/O", 0, 0), ("virtual memory", 0, 0),
            ("processes and threads started", 1, 13699), ("DxgKrnl QueuePacket start events", 2, 27397),
            ("DxgKrnl Present events (frames)", 1, 13699), ("DxgKrnl host signals", 0, 0),
            ("DxgKrnl profiler entries (nested)", 2, 27397), ("file handle cleanup and close", 0, 0),
            ("file name and rundown records", 0, 0), ("file events, unclassified", 0, 0),
            ("  system calls into ntoskrnl.exe", 2, 27397), ("  system calls into win32k.sys", 1, 13699),
        ] { expected.push(row(name, count, rate)); }
        expected.push(String::new());
        expected.push("illustrative prices (whole machine; each event priced as one crossing at the boundary probe's bare-metal means; not a model of a service):".into());
        for (name, count, rate, what) in [
            ("system call entries", 3, 41096, "system call"),
            ("file requests (unvalidated list)", 2, 27397, "round trip"),
            ("file cleanup and close", 0, 0, "round trip"),
            // 2 QueuePacket starts - 16.9 x 1 Present -> 0 submits; + 1 Present
            ("GPU submits (est.), presents, signals", 1, 13699, "round trip"),
        ] { expected.push(format!("  {name:<40} {count} ({rate}/s) x {what}: ")); }
        expected.push("  GPU submits estimated as QueuePacket starts minus 16.9 per Present (gcal-1: RTX 3070 Ti, NVIDIA 621.47, hardware GPU scheduling on, a FIFO Vulkan swapchain in a window); another driver, scheduling or present mode needs its own calibration".into());
        expected.push("per frame (1 Present events, 13698.6/s; one per vkQueuePresentKHR in gcal-1): 3.0 system calls, 2.0 QueuePacket events, 0.0 GPU submits (est.), 0.0 host signals, 2.0 file requests".into());
        assert_eq!(lines, expected);
        assert!(crate::profile::fixture_lines(DUMP, false, false, None).is_empty());
    }

    #[test]
    fn process_fields_parse_names_with_spaces_and_padded_pids() {
        assert_eq!(proc_field(" Idle (   0)"), Some(("Idle".into(), 0)));
        assert_eq!(proc_field("My App.exe (1234)"), Some(("My App.exe".into(), 1234)));
        assert_eq!(proc_field("broken"), None);
    }

    #[test]
    fn counts_follow_the_tree_and_skip_completions() {
        let (_, c) = read(DUMP.as_bytes()).unwrap();
        let set = tree(&c, &roots_by_name(&c, "game.exe"));
        let pids: BTreeSet<u64> = set.iter().map(|&k| c.insts[k].pid).collect();
        assert_eq!(pids, [100, 101].into());
        let game = *roots_by_name(&c, "game.exe").iter().next().unwrap();
        let t = |g: usize| c.by_inst.iter().filter(|((gg, p), _)| *gg == g && set.contains(p)).map(|(_, v)| *v).sum::<u64>();
        assert_eq!(t(1), 1, "one FileIoRead by helper; OpEnd is not counted");
        assert_eq!(t(5), 2, "both QueuePacket layouts are counted");
        assert_eq!(t(6), 1);
        assert_eq!(t(8), 1, "the Idle profiler entry is outside the tree");
        assert_eq!(sum(&c.cswitch_in, &|p| set.contains(&p)), 2);
        assert_eq!(sum(&c.cswitch_cross, &|p| set.contains(&p)), 1, "the switch from Idle is not a cross-process switch");
        assert_eq!(c.dxg_functions.get("4015").and_then(|m| m.get(&game)), Some(&1));
        assert_eq!((c.first_us, c.last_us), (Some(10), 83));
        assert_eq!(t(0), 2, "system call entries in the tree; exits are not counted");
        let m = |k: &str| c.syscall_module.get(k).map(|per| sum(per, &|p| set.contains(&p))).unwrap_or(0);
        assert_eq!((m("ntoskrnl.exe"), m("win32k.sys")), (1, 1));
    }

    #[test]
    fn used_etw_layouts_require_their_columns_and_report_malformed_rows() {
        let switches = "BeginHeader
CSwitch,TimeStamp,New Process Name ( PID),PreviousOwner
EndHeader
CSwitch,1,root.exe (10),Idle (0)
CSwitch,2,root.exe (10),other.exe (11)";
        let error = |dump: &str| read(dump.as_bytes()).err().unwrap_or_else(|| "accepted".into());
        assert_eq!(error(switches), "CSwitch has no 'Old Process Name ( PID)' column");
        for (event, column) in [("P-Start", "ParentPID"), ("P-DCStart", "ParentPID"), ("CSwitch", "TimeStamp"),
            ("SysCallEnter", "Image!Function"), ("Microsoft-Windows-DxgKrnl/Profiler/win:Start", "Function")] {
            let bad = DUMP.lines().map(|line| if line.starts_with(&format!("{event},  TimeStamp")) {
                line.replace(column, "Missing")
            } else { line.into() }).collect::<Vec<_>>().join("\n");
            let err = error(&bad);
            assert!(err.contains(event) && err.contains(column), "{err}");
        }
        let missing = DUMP.lines().filter(|l| !l.starts_with("CSwitch,  TimeStamp")).collect::<Vec<_>>().join("\n");
        assert!(error(&missing).contains("CSwitch"));
        let damaged = DUMP.to_owned() + "CSwitch,84,broken\nP-Start,85,child.exe (7),bad,1\n"
            + "FileIoRead,bad,game.exe (100)\nFileIoRead,87,broken\nSysCallEnter,88,game.exe (100)\nCSwitch\n";
        let (_, c) = read(damaged.as_bytes()).unwrap();
        assert_eq!(c.malformed_rows, 6);
        assert_eq!(c.cswitch_in.values().sum::<u64>(), 3, "valid switches are still counted");
    }

    #[test]
    fn a_column_that_moves_between_layouts_is_refused() {
        let bad = DUMP.replace(
            "Microsoft-Windows-DxgKrnl/QueuePacket/win:Start,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext, SubmitSequence",
            "Microsoft-Windows-DxgKrnl/QueuePacket/win:Start,  TimeStamp,     ThreadID, Process Name ( PID), CPU, hContext, SubmitSequence",
        );
        assert!(read(bad.as_bytes()).is_err());
    }

    #[test]
    fn a_counted_event_without_a_process_column_is_refused() {
        let bad = DUMP.replace("FileIoRead,  TimeStamp,     Process Name ( PID),", "FileIoRead,  TimeStamp,     Owner,");
        assert!(read(bad.as_bytes()).is_err());
    }

    // Pid reuse, as in build B3 on 2026-12-07. codex (40) runs from before
    // the trace; its creator pid 7 died long ago. The build (cargo, 10) starts
    // in the trace, and one of its rustc processes gets pid 7. rustc 7 ends;
    // late.exe then names 7 as its creator; then node reuses pid 7 and
    // starts link (12). A long-running editor (60) and its worker (61) are
    // in the rundown together.
    const REUSE: &str = "BeginHeader
P-DCStart,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
P-Start,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
P-End,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
FileIoRead,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
EndHeader
P-DCStart, 10, codex.exe (40), 7, 1
P-DCStart, 11, worker.exe (61), 60, 1
P-DCStart, 12, editor.exe (60), 1, 1
P-DCStart, 13, helper.exe (62), 60, 1
P-Start, 20, cargo.exe (10), 99, 1
P-Start, 21, rustc.exe (7), 10, 1
FileIoRead, 22, codex.exe (40), 1, x (1)
FileIoRead, 25, rustc.exe (7), 1, x (1)
P-End, 30, rustc.exe (7), 10, 1
P-Start, 31, late.exe (13), 7, 1
P-Start, 32, node.exe (7), 77, 1
FileIoRead, 33, node.exe (7), 1, x (1)
P-Start, 34, link.exe (12), 7, 1
FileIoRead, 35, link.exe (12), 1, x (1)
FileIoRead, 36, cargo.exe (10), 1, x (1)
";

    #[test]
    fn a_reused_pid_does_not_pull_unrelated_processes_into_the_tree() {
        let (_, c) = read(REUSE.as_bytes()).unwrap();
        let set = tree(&c, &roots_by_name(&c, "cargo.exe"));
        let names: BTreeSet<&str> = set.iter().map(|&k| c.insts[k].name.as_str()).collect();
        assert_eq!(names, ["cargo.exe", "rustc.exe"].into(), "codex, late (creator ended), node (reused pid) and link stay out");
        let files = c.by_inst.iter().filter(|((g, k), _)| *g == 1 && set.contains(k)).map(|(_, v)| *v).sum::<u64>();
        assert_eq!(files, 2, "rustc's read before it ended and cargo's; not node's under the reused pid");
    }

    // The rundown gives no creation times, so a rundown process's creator
    // cannot be told from a later process that reused its pid: worker (61)
    // and helper (62) name 60, and editor (60) may or may not be the process
    // that made them, whichever comes first in the rundown.
    #[test]
    fn rundown_ancestry_is_left_unresolved() {
        let (_, c) = read(REUSE.as_bytes()).unwrap();
        let set = tree(&c, &roots_by_name(&c, "editor.exe"));
        let names: BTreeSet<&str> = set.iter().map(|&k| c.insts[k].name.as_str()).collect();
        assert_eq!(names, ["editor.exe"].into(), "neither worker (before editor) nor helper (after it) is linked");
        assert_eq!(c.rundown_unresolved, 4, "codex, worker, editor and helper name a creator");
    }

    // cargo (10) is started by the sampler (99) and ends; pid 10 is then
    // reused by tool.exe, started by 5, which starts x.exe (11). A second
    // trace has two starts of pid 10 by 99.
    const LIFE: &str = "BeginHeader
P-DCStart,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
P-Start,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
P-End,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
FileIoRead,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
FileIoCleanup,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
FileIoClose,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
FileIoFileRundown,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
FileIoName,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
FileIoNewKind,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
EndHeader
P-Start, 20, cargo.exe (10), 99, 1
P-Start, 21, rustc.exe (7), 10, 1
FileIoRead, 22, rustc.exe (7), 1, x (1)
FileIoCleanup, 23, rustc.exe (7), 1, x (1)
FileIoClose, 24, rustc.exe (7), 1, x (1)
FileIoFileRundown, 25, rustc.exe (7), 1, x (1)
FileIoName, 26, rustc.exe (7), 1, x (1)
FileIoNewKind, 27, rustc.exe (7), 1, x (1)
P-End, 30, rustc.exe (7), 10, 1
FileIoRead, 31, rustc.exe (7), 1, x (1)
FileIoRead, 32, rustc.exe (7), 1, x (1)
P-End, 40, cargo.exe (10), 99, 1
P-Start, 50, tool.exe (10), 5, 1
P-Start, 51, x.exe (11), 10, 1
FileIoRead, 52, x.exe (11), 1, x (1)
";

    fn in_tree(c: &Counts, set: &BTreeSet<usize>, g: usize) -> u64 {
        c.by_inst.iter().filter(|((gg, k), _)| *gg == g && set.contains(k)).map(|(_, v)| *v).sum()
    }

    #[test]
    fn the_root_is_the_one_start_by_the_sampler() {
        let (_, c) = read(LIFE.as_bytes()).unwrap();
        let r = root_by_start(&c, 10, 99).unwrap();
        assert_eq!(c.insts[r].name, "cargo.exe");
        assert_eq!((c.insts[r].start_us, c.insts[r].end_us), (Some(20), Some(40)));
        let names: BTreeSet<&str> = tree(&c, &[r].into()).iter().map(|&k| c.insts[k].name.as_str()).collect();
        assert_eq!(names, ["cargo.exe", "rustc.exe"].into(), "tool.exe reused pid 10 later; it and x.exe stay out");
        assert!(root_by_start(&c, 10, 77).is_err(), "no start of pid 10 by 77");
        let two = LIFE.replace("P-Start, 50, tool.exe (10), 5, 1", "P-Start, 50, tool.exe (10), 99, 1");
        let (_, c2) = read(two.as_bytes()).unwrap();
        assert!(root_by_start(&c2, 10, 99).is_err(), "two starts of pid 10 by 99 are ambiguous");
    }

    #[test]
    fn tree_rate_interval_includes_a_surviving_child() {
        // Run this report in a child test process so its CLI output can be asserted.
        let name = "etw::tests::tree_rate_interval_includes_a_surviving_child";
        if std::env::var_os("CROSSINGS_TEST_TREE_REPORT").is_some() {
            let dump = "BeginHeader
P-Start,TimeStamp,Process Name ( PID),ParentPID
P-End,TimeStamp,Process Name ( PID)
FileIoRead,TimeStamp,Process Name ( PID)
EndHeader
P-Start,0,root.exe (10),99
P-Start,100,child.exe (11),10
P-End,1000000,root.exe (10)
FileIoRead,2000000,child.exe (11)
P-End,2500000,child.exe (11)
FileIoRead,4000000,other.exe (12)";
            let (_, c) = read(dump.as_bytes()).unwrap();
            let r = root_by_start(&c, 10, 99).unwrap();
            report(&c, Some(&tree(&c, &[r].into())), Some(r), &[], &[]);
            let open = dump.replace("P-End,2500000,child.exe (11)\n", "");
            let (_, c) = read(open.as_bytes()).unwrap();
            let r = root_by_start(&c, 10, 99).unwrap();
            assert_eq!(tree_interval(&c, &tree(&c, &[r].into()), Some(r)).1, 4_000_000);
            return;
        }
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"]).env("CROSSINGS_TEST_TREE_REPORT", "1").output().unwrap();
        assert!(out.status.success());
        let report = String::from_utf8(out.stdout).unwrap();
        let header = report.lines().find(|line| line.starts_with("tree rates")).unwrap();
        assert_eq!(header, "tree rates per second of: root start to last tree end, 0.00-2.50 s into the trace (2.50 s)");
        let row = report.lines().find(|line| line.starts_with("file requests")).unwrap();
        assert!(row.split_whitespace().collect::<Vec<_>>().ends_with(&["1", "0", "2", "0"]), "{row}");
    }

    #[test]
    fn the_root_line_says_whether_the_whole_workload_is_traced() {
        let (_, c) = read(LIFE.as_bytes()).unwrap();
        let r = root_by_start(&c, 10, 99).unwrap();
        assert_eq!(root_line(&c, r), "root cargo.exe: P-Start 0.00 s, P-End 0.00 s into the trace: the whole workload is traced");
        let open = LIFE.replace("P-End, 40, cargo.exe (10), 99, 1
", "");
        let (_, c) = read(open.as_bytes()).unwrap();
        let r = root_by_start(&c, 10, 99).unwrap();
        assert_eq!(root_line(&c, r), "root cargo.exe: P-Start 0.00 s into the trace, no P-End: only part of the workload is traced");
    }

    #[test]
    fn named_roots_exclude_post_exit_events() {
        let dump = LIFE.replace("P-Start, 50,", "FileIoRead, 45, cargo.exe (10), 1, x (1)\nP-Start, 50,");
        let (_, c) = read(dump.as_bytes()).unwrap();
        let roots = roots_by_name(&c, "cargo.exe");
        let set = tree(&c, &roots);
        assert_eq!((roots.len(), in_tree(&c, &set, FILE_REQ)), (1, 1));
        assert_eq!(c.after_end[&root_by_start(&c, 10, 99).unwrap()], 1);
    }

    #[test]
    fn events_after_a_process_ended_are_not_charged_to_it() {
        let (_, c) = read(LIFE.as_bytes()).unwrap();
        let set = tree(&c, &[root_by_start(&c, 10, 99).unwrap()].into());
        assert_eq!(in_tree(&c, &set, FILE_REQ), 1, "only rustc's read before its P-End");
        let rustc = c.insts.iter().position(|i| i.name == "rustc.exe" && i.start_us.is_some()).unwrap();
        assert_eq!(c.after_end.get(&rustc), Some(&2), "the two reads after its end are reported, not attributed");
    }

    #[test]
    fn file_events_are_split_into_requests_lifecycle_records_and_unclassified() {
        let (_, c) = read(LIFE.as_bytes()).unwrap();
        let set = tree(&c, &[root_by_start(&c, 10, 99).unwrap()].into());
        assert_eq!(in_tree(&c, &set, FILE_REQ), 1, "Read");
        assert_eq!(in_tree(&c, &set, FILE_LIFECYCLE), 2, "Cleanup and Close");
        assert_eq!(in_tree(&c, &set, FILE_RECORDS), 2, "FileRundown and Name");
        assert_eq!(in_tree(&c, &set, FILE_OTHER), 1, "a kind the list does not know");
    }

    // Scheduled CPU time from context switches (owner's review of
    // 2026-12-08, finding 4): each thread's time from its switch-in to its
    // next switch-out, charged to the instance it was switched in for.
    #[test]
    fn scheduled_cpu_time_pairs_each_threads_switch_in_with_its_switch_out() {
        let dump = "BeginHeader
P-DCStart,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
CSwitch,  TimeStamp, New Process Name ( PID),    New TID, NPri, NQnt, TmSinceLast, WaitTime, Old Process Name ( PID),    Old TID
FileIoRead,  TimeStamp,     Process Name ( PID),   ThreadID, LoggingProcessName ( PID)
EndHeader
P-DCStart, 10, root.exe (10), 4, 1
P-DCStart, 11, other.exe (11), 4, 1
CSwitch, 100, root.exe (10), 5, 9, -1, 0, 0, Idle (   0), 0
CSwitch, 150, other.exe (11), 6, 9, -1, 0, 0, root.exe (10), 5
CSwitch, 160, root.exe (10), 7, 9, -1, 0, 0, Idle (   0), 0
CSwitch, 200, Idle (   0), 0, 9, -1, 0, 0, root.exe (10), 7
CSwitch, 210, Idle (   0), 0, 9, -1, 0, 0, other.exe (11), 9
CSwitch, 220, root.exe (10), 8, 9, -1, 0, 0, Idle (   0), 0
CSwitch, 230, root.exe (10), 8, 9, -1, 0, 0, Idle (   0), 0
CSwitch, 240, Idle (   0), 0, 9, -1, 0, 0, root.exe (10), 8
CSwitch, 300, root.exe (10), 5, 9, -1, 0, 0, Idle (   0), 0
FileIoRead, 400, other.exe (11), 6, x (1)
";
        let (_, c) = read(dump.as_bytes()).unwrap();
        let root: BTreeSet<usize> = roots_by_name(&c, "root.exe");
        let other: BTreeSet<usize> = roots_by_name(&c, "other.exe");
        // root: tid 5 100-150 (50), tid 7 160-200 (40), tid 8 230-240 (10; its
        // switch-in at 220 is dropped by the second one at 230), tid 5 again
        // 300 to the last event at 400 (100).
        assert_eq!(oncpu_us(&c, &root), Some(200));
        // other: tid 6 from 150 to the last event (250); tid 9's switch-out at
        // 210 has no switch-in and adds nothing.
        assert_eq!(oncpu_us(&c, &other), Some(250));
        assert_eq!((c.oncpu_out_without_in, c.oncpu_in_twice, c.oncpu_open_at_end), (1, 1, 2));
        // The idle threads (pid 0) are never counted.
        assert_eq!(c.oncpu_us.keys().filter(|&&k| c.insts[k].pid == 0).count(), 0);
        // Without thread ids the time is unavailable, not zero.
        let no_tids = dump.replace("New TID", "NewThread").replace("Old TID", "OldThread");
        let (_, c) = read(no_tids.as_bytes()).unwrap();
        assert_eq!(oncpu_us(&c, &roots_by_name(&c, "root.exe")), None);
    }

    #[test]
    fn every_dxgkrnl_event_kind_is_counted_per_process() {
        // GPU calibration (2026-12-13): every DxgKrnl kind, grouped or not,
        // per instance; a kind without a process column counts machine-wide
        // only; events of a pid after its end stay outside the tree.
        let dump = "\
BeginHeader
P-Start,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
P-End,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
Microsoft-Windows-DxgKrnl/Present/win:Info,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
Microsoft-Windows-DxgKrnl/QueuePacket/win:Start,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
Microsoft-Windows-DxgKrnl/DmaPacket/win:Info,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
Microsoft-Windows-DxgKrnl/VSyncInterrupt/win:Info,  TimeStamp, CPU, VidPnTargetId
EndHeader
P-Start, 10, gc.exe (10), 4, 1
P-Start, 11, other.exe (11), 4, 1
Microsoft-Windows-DxgKrnl/DmaPacket/win:Info, 20, gc.exe (10), 5, 0, 0x1
Microsoft-Windows-DxgKrnl/DmaPacket/win:Info, 21, gc.exe (10), 5, 0, 0x1
Microsoft-Windows-DxgKrnl/DmaPacket/win:Info, 22, other.exe (11), 6, 0, 0x2
Microsoft-Windows-DxgKrnl/VSyncInterrupt/win:Info, 23, 0, 1
Microsoft-Windows-DxgKrnl/QueuePacket/win:Start, 24, gc.exe (10), 5, 0, 0x1
Microsoft-Windows-DxgKrnl/Present/win:Info, 25, gc.exe (10), 5, 0, 0x1
P-End, 30, gc.exe (10), 4, 1
Microsoft-Windows-DxgKrnl/DmaPacket/win:Info, 31, gc.exe (10), 5, 0, 0x1
";
        let (_, c) = read(dump.as_bytes()).unwrap();
        let tree_set = tree(&c, &roots_by_name(&c, "gc.exe"));
        let kinds = |set: Option<&BTreeSet<usize>>| dxg_kind_counts(&c, set);
        assert_eq!(kinds(Some(&tree_set)), vec![
            ("DmaPacket/win:Info".to_string(), 2),
            ("Present/win:Info".to_string(), 1),
            ("QueuePacket/win:Start".to_string(), 1),
        ]);
        assert_eq!(kinds(None), vec![
            ("DmaPacket/win:Info".to_string(), 4),
            ("Present/win:Info".to_string(), 1),
            ("QueuePacket/win:Start".to_string(), 1),
            ("VSyncInterrupt/win:Info".to_string(), 1),
        ]);
        // The grouped counts are unchanged by the per-kind record.
        let g = |name: &str| GROUPS.iter().position(|(n, _)| *n == name).unwrap();
        assert_eq!(c.by_inst.iter().filter(|((gg, _), _)| *gg == g("DxgKrnl QueuePacket start events")).map(|(_, v)| *v).sum::<u64>(), 1);
        assert_eq!(c.malformed_rows, 0);
        let lines = dxg_kind_lines(&c, Some(&tree_set));
        assert_eq!(lines[0], "DxgKrnl events by kind (tree; whole machine beside it):");
        assert_eq!(lines[1], format!("  {:<60} {:>10} {:>12}", "DmaPacket/win:Info", 2, 4));
        assert_eq!(lines.last().unwrap(), "  kinds counted without a process (machine only): VSyncInterrupt/win:Info");
    }

    #[test]
    fn gpu_rows_follow_the_gcal_1_calibration() {
        // gcal-1 (2026-12-19): one Present per vkQueuePresentKHR; one
        // QueuePacket start per vkQueueSubmit plus about 16.9 per present
        // (the present path); one SignalSynchronizationObjectFromCpu per host
        // signal, while VidSchiSignalSynchronizationObjectFromCpu also rises
        // for semaphore-free submits and is not counted as a signal.
        let mut dump = String::from("\
BeginHeader
P-Start,  TimeStamp,     Process Name ( PID),  ParentPID,  SessionID
Microsoft-Windows-DxgKrnl/Present/win:Info,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
Microsoft-Windows-DxgKrnl/QueuePacket/win:Start,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
Microsoft-Windows-DxgKrnl/SignalSynchronizationObjectFromCpu/win:Info,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
Microsoft-Windows-DxgKrnl/VidSchiSignalSynchronizationObjectFromCpu/win:Info,  TimeStamp,     Process Name ( PID),   ThreadID, CPU, hContext
EndHeader
P-Start, 10, gc.exe (10), 4, 1
");
        let mut ts = 20;
        let mut ev = |name: &str, n: usize, dump: &mut String| for _ in 0..n {
            dump.push_str(&format!("Microsoft-Windows-DxgKrnl/{name}, {ts}, gc.exe (10), 5, 0, 0x1\n"));
            ts += 1;
        };
        ev("Present/win:Info", 2, &mut dump);
        ev("QueuePacket/win:Start", 40, &mut dump);
        ev("SignalSynchronizationObjectFromCpu/win:Info", 1, &mut dump);
        ev("VidSchiSignalSynchronizationObjectFromCpu/win:Info", 3, &mut dump);
        let (_, c) = read(dump.as_bytes()).unwrap();
        let set = tree(&c, &roots_by_name(&c, "gc.exe"));
        let g = |name: &str| GROUPS.iter().position(|(n, _)| *n == name).unwrap();
        let t = |gi: usize| c.by_inst.iter().filter(|((gg, p), _)| *gg == gi && set.contains(p)).map(|(_, v)| *v).sum::<u64>();
        assert_eq!(t(g("DxgKrnl host signals")), 1, "only SignalSynchronizationObjectFromCpu is a host signal");
        assert_eq!(t(g("DxgKrnl Present events (frames)")), 2);
        // 40 - 16.9 x 2 = 6.2 -> 6 submits; never below zero.
        assert_eq!(gpu_submits_estimate(40, 2), 6);
        assert_eq!(gpu_submits_estimate(10, 2), 0);
        let mut lines = Vec::new();
        report_to(&c, Some(&set), None, &[], &[], |line| lines.push(line));
        assert!(lines.iter().any(|l| l.starts_with(&format!("  {:<40} 9 (", "GPU submits (est.), presents, signals"))),
            "6 estimated submits + 2 presents + 1 host signal are priced, not 40 + 2 + 3: {lines:?}");
        assert!(lines.iter().any(|l| l.starts_with("  GPU submits estimated as QueuePacket starts minus 16.9 per Present")));
        assert!(lines.iter().any(|l| l.starts_with("per frame (2 Present events,") && l.contains("20.0 QueuePacket events, 3.0 GPU submits (est.)")), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("not yet validated as frames")));
    }
}
