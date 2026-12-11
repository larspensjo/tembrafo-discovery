//! Optional reports from the same pass that reads the crossing-rate rows.
//! New xperf layouts are assumed from the text dump format. Check the names
//! and values against the first 30 s dump before using these figures.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::etw::{
    self, get, proc_field, Counts, Header, Inst, FILE_LIFECYCLE, FILE_OTHER, FILE_RECORDS, FILE_REQ, GROUPS,
};

const SAMPLE: &str = "SampledProfile";
const STACK: &str = "Stack";
const READY: &str = "ReadyThread";
const PROCESS: &str = "Process Name ( PID)";
const IMAGE_EVENTS: &[&str] = &[
    "ImageLoad", "ImageUnload", "ImageDCStart", "Image/Load", "Image/Unload", "Image/DCStart",
    "I-Start", "I-End", "I-DCStart", "I-DCEnd",
];
const ROOT_GROUPS: [usize; 5] = [0, FILE_REQ, FILE_LIFECYCLE, FILE_RECORDS, FILE_OTHER];

/// Events whose wrongly described layout costs only a profile section.
pub(crate) fn is_optional_event(event: &str) -> bool {
    matches!(event, SAMPLE | STACK | READY) || IMAGE_EVENTS.contains(&event)
}

fn column(header: &Header, event: &str, names: &[&str]) -> Result<Option<usize>, String> {
    for name in names {
        if let Some(position) = header.index(event, name)? {
            return Ok(Some(position));
        }
    }
    Ok(None)
}

fn required(header: &Header, event: &str, names: &[&str]) -> Result<usize, String> {
    column(header, event, names)?.ok_or_else(|| format!("{event} has no '{}' column", names[0]))
}

fn layout<const N: usize>(header: &Header, event: &str, names: [&[&str]; N]) -> Result<[usize; N], String> {
    let mut positions = [0; N];
    for (position, names) in positions.iter_mut().zip(names) {
        *position = required(header, event, names)?;
    }
    Ok(positions)
}

fn integer(s: &str) -> Option<u64> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16).ok();
    }
    s.parse().ok()
}

fn number(fields: &[&str], position: usize) -> Option<u64> {
    integer(get(fields, Some(position))?)
}

// For this x64 experiment, addresses at or above the start of the canonical
// kernel half are kernel addresses. The sampled execution mode comes from
// the IP, independently of the process and the rest of the stack.
fn kernel(address: u64) -> bool {
    address >= 0xFFFF800000000000
}

#[derive(Clone, Copy)]
struct Span {
    start: u64,
    end: u64,
    exclude_start: bool,
}

impl Span {
    fn closed(start: u64, end: u64) -> Self {
        Self { start, end, exclude_start: false }
    }

    fn contains(self, timestamp: u64) -> bool {
        (timestamp > self.start || (!self.exclude_start && timestamp == self.start)) && timestamp <= self.end
    }

    fn overlap(self, start: u64, end: u64) -> u64 {
        self.end.min(end).saturating_sub(self.start.max(start))
    }
}

pub(crate) struct CounterWindow {
    flagged: Vec<String>,
    notes: Vec<String>,
    start_filetime: u64,
    end_filetime: u64,
    created: u64,
    pid: u64,
    parent: Option<u64>,
}

impl CounterWindow {
    pub(crate) fn from_csv(csv: &str, allow_flagged: bool) -> Result<Self, String> {
        let run = super::parse(csv)?;
        let (flagged, notes) = super::checked_marks(&run, allow_flagged)?;
        let meta = |name| -> Result<u64, String> {
            run.meta.get(name).and_then(|v| v.parse().ok()).ok_or_else(|| format!("missing or invalid {name}"))
        };
        let pid = meta("workload_pid")?;
        let created = meta("workload_created")?;
        if !run.meta.contains_key("window_end") {
            return Err("no window_end in the file".into());
        }
        if run.snaps.is_empty() {
            return Err("no snapshots in the file".into());
        }
        let (a, b) = super::window(&run)?;
        let bounds = |i: usize, k| -> Result<u64, String> {
            let snap = &run.snaps[i];
            let t: f64 = run.meta[k].parse().map_err(|_| format!("bad {k}"))?;
            if !(if k == "window_start" { snap.t <= t } else { snap.t >= t }) {
                return Err(format!("no snapshot bounding {k}"));
            }
            snap.filetime.ok_or_else(|| format!("no FILETIME in the snapshot bounding {k}"))
        };
        Ok(Self {
            flagged, notes,
            start_filetime: bounds(a, "window_start")?, end_filetime: bounds(b, "window_end")?,
            created, pid, parent: run.meta.get("sampler_pid").map(|_| meta("sampler_pid")).transpose()?,
        })
    }

    fn span(&self, c: &Counts, has_create_time: bool, creation: &HashMap<usize, u64>) -> Result<Span, String> {
        // The older dump layout (including same-2) has no creation FILETIME.
        // There the unique start of this PID by the sampler is the anchor,
        // and the sampler's workload_created supplies its wall-clock time.
        if !has_create_time && self.parent.is_none() {
            return Err("sampler_pid is needed when P-Start has no creation FILETIME".into());
        }
        let mut starts = c.insts.iter().enumerate().filter_map(|(k, inst)| {
            let ts = inst.start_us?;
            let matches = if has_create_time {
                creation.get(&k) == Some(&self.created)
            } else {
                self.parent == Some(inst.ppid)
            };
            (inst.pid == self.pid && matches).then_some(ts)
        });
        let anchor = starts.next().ok_or("workload P-Start is not in the trace")?;
        if starts.next().is_some() {
            return Err("workload P-Start is ambiguous in the trace".into());
        }
        let map = |filetime: u64| -> Result<u64, String> {
            let delta = i128::from(filetime) - i128::from(self.created);
            // FILETIME is in 100 ns units. Round the signed offset to the
            // nearest trace microsecond, as in the same-2 hand alignment.
            let us = delta.signum() * ((delta.abs() + 5) / 10);
            u64::try_from(i128::from(anchor) + us).map_err(|_| "counter window is outside the trace time range".into())
        };
        let start = map(self.start_filetime)?;
        let end = map(self.end_filetime)?;
        if start >= end {
            return Err("counter window holds no trace interval".into());
        }
        Ok(Span::closed(start, end))
    }
}

#[derive(Default)]
struct WindowRows {
    groups: [Vec<u64>; GROUPS.len()],
    file_ops: BTreeMap<String, Vec<u64>>,
    syscall_modules: BTreeMap<String, Vec<u64>>,
    switches: Vec<u64>,
    cross: Vec<u64>,
}

fn count_in(times: &[u64], span: Span) -> usize {
    times.iter().filter(|&&timestamp| span.contains(timestamp)).count()
}

fn record_time(rows: &mut BTreeMap<String, Vec<u64>>, key: &str, ts: u64) {
    if let Some(times) = rows.get_mut(key) {
        times.push(ts);
    } else {
        rows.insert(key.to_string(), vec![ts]);
    }
}

type Mapping = BTreeMap<u64, (u64, usize)>;
/// Per base, the mapping states in time order: (from, loaded size and id).
type History = BTreeMap<u64, Vec<(u64, Option<(u64, usize)>)>>;

#[derive(Default)]
struct Images {
    kernel: Mapping,
    user: HashMap<usize, Mapping>,
    kernel_history: History,
    user_history: HashMap<usize, History>,
    names: Vec<String>,
    ids: HashMap<String, usize>,
}

impl Images {
    /// `rundown` marks a snapshot of an image already loaded (DCStart,
    /// DCEnd): with no earlier record of its base it counts from time 0.
    fn update(&mut self, inst: Option<usize>, base: u64, loaded: Option<(u64, &str)>, ts: u64, rundown: bool) {
        let (map, history) = if kernel(base) {
            (&mut self.kernel, &mut self.kernel_history)
        } else if let Some(inst) = inst {
            (self.user.entry(inst).or_default(), self.user_history.entry(inst).or_default())
        } else {
            return;
        };
        let state = loaded.map(|(size, name)| {
            let name = basename(name).to_ascii_lowercase();
            let id = *self.ids.entry(name.clone()).or_insert_with(|| {
                self.names.push(name);
                self.names.len() - 1
            });
            (size, id)
        });
        match state {
            Some(state) => { map.insert(base, state); }
            None => { map.remove(&base); }
        }
        let states = history.entry(base).or_default();
        let from = if rundown && states.is_empty() { 0 } else { ts };
        states.push((from, state));
    }

    /// The module mapped at `address` now, at the row being read.
    fn module(&self, inst: Option<usize>, address: u64) -> Option<usize> {
        let map = if kernel(address) { &self.kernel } else { self.user.get(&inst?)? };
        let (&base, &(size, id)) = map.range(..=address).next_back()?;
        (address - base < size).then_some(id)
    }

    /// The module mapped at `address` at the earlier time `at`, for a frame
    /// printed after its sample (review of 2026-12-11). An address with no
    /// image mapped at that time stays unmapped.
    fn module_at(&self, inst: Option<usize>, address: u64, at: u64) -> Option<usize> {
        let history = if kernel(address) { &self.kernel_history } else { self.user_history.get(&inst?)? };
        for (&base, states) in history.range(..=address).rev() {
            let state = states.iter().rev().find(|(from, _)| *from <= at).and_then(|(_, state)| *state);
            if let Some((size, id)) = state {
                return (address - base < size).then_some(id);
            }
        }
        None
    }
}

fn basename(s: &str) -> &str {
    s.trim_matches('"').rsplit(['\\', '/']).next().unwrap_or(s)
}

/// Who a profile row belongs to. The profile code only looks up the
/// reader's process table and never adds to it, so the existing report
/// cannot depend on profile rows; a pid with no current instance keeps its
/// pid and name here (pointed check of 2026-12-10).
#[derive(Clone)]
enum Owner {
    Inst(usize),
    Pid(u64, String),
}

impl Owner {
    fn of(c: &Counts, pid: u64, name: &str) -> Self {
        c.current_instance(pid).map_or_else(|| Self::Pid(pid, name.to_string()), Self::Inst)
    }

    fn inst(&self) -> Option<usize> {
        match self { Self::Inst(k) => Some(*k), Self::Pid(..) => None }
    }

    fn name<'a>(&'a self, c: &'a Counts) -> &'a str {
        match self { Self::Inst(k) => &c.insts[*k].name, Self::Pid(_, name) => name }
    }
}

struct Sample {
    ts: u64,
    owner: Owner,
    kernel: bool,
    module: Option<usize>,
    // At most one occurrence of each module in this sample's stack.
    modules: Vec<(bool, Option<usize>)>,
    frames: u64,
    ambiguous: bool,
}

#[derive(Clone)]
enum Readier {
    Process(Owner),
    Interrupt,
    Unknown,
}

struct PendingWait {
    inst: Option<usize>,
    pid: u64,
    start: u64,
    reason: Option<usize>,
    ready: Option<(u64, Readier)>,
}

struct Wait {
    out: PendingWait,
    inst: usize,
    end: u64,
}

/// How an image row gives its extent: a size, or an end address (the
/// layout of the test trace of 2026-12-11: `BaseAddr`, `EndAddr`).
#[derive(Clone, Copy)]
enum Extent {
    Size(usize),
    End(usize),
}

struct ImageColumns {
    time: usize,
    process: usize,
    base: usize,
    load: Option<(Extent, usize)>, // extent, file name
}

#[derive(Clone, Copy)]
struct SampleColumns {
    time: usize,
    tid: usize,
    ip: usize,
    process: usize,
    count: Option<usize>,
}

#[derive(Default)]
struct Layouts {
    sample: Option<Result<SampleColumns, String>>,
    stack: Option<Result<[usize; 4], String>>,
    ready: Option<Result<[usize; 3], String>>,
    ready_context: Option<usize>,
    ready_flags: Option<usize>,
    switch: Option<Result<[usize; 3], String>>,
    wait_reason: Option<usize>,
    image: BTreeMap<&'static str, Result<ImageColumns, String>>,
    thread: BTreeMap<&'static str, usize>,
    created: Option<Result<Option<usize>, String>>,
}

#[derive(Default)]
pub(crate) struct Profile {
    lifetime: bool,
    temporal: bool,
    seen: BTreeSet<&'static str>,
    errors: BTreeSet<String>,
    image_errors: BTreeSet<String>,
    malformed: BTreeMap<&'static str, u64>,
    layouts: Layouts,
    images: Images,
    samples: Vec<Sample>,
    invalid_sample_count: bool,
    sample_keys: HashMap<(u64, u64), Option<usize>>,
    unattached: u64,
    unattached_times: Vec<u64>,
    waiting_frames: HashMap<(u64, u64), Vec<(u64, u64)>>,
    frame_clock: u64,
    switch_rows_seen: bool,
    decoded_states: u64,
    undecoded_states: u64,
    pending: HashMap<u64, PendingWait>,
    waits: Vec<Wait>,
    abandoned_waits: u64,
    reasons: BTreeMap<String, usize>,
    root_groups: HashMap<usize, [Vec<u64>; ROOT_GROUPS.len()]>,
    cpu: Vec<(usize, u64, u64)>,
    counter: Option<CounterWindow>,
    window_rows: WindowRows,
    creation: HashMap<usize, u64>,
}

impl Profile {
    pub(crate) fn new(lifetime: bool, counter: Option<CounterWindow>) -> Self {
        Self { lifetime, counter, ..Self::default() }
    }

    pub(crate) fn header(&mut self, header: &Header) {
        let has = |event| header.layouts.contains_key(event);
        self.temporal = self.lifetime || [SAMPLE, STACK, READY].into_iter().any(has);
        self.layouts.sample = Some((|| {
            let [time, tid, ip, process] = layout(header, SAMPLE, [
                &["TimeStamp"], &["ThreadID", "ThreadId", "TID"], &["InstructionPointer", "IP", "PrgrmCtr"], &[PROCESS],
            ])?;
            let count = column(header, SAMPLE, &["Count"])?;
            Ok(SampleColumns { time, tid, ip, process, count })
        })());
        self.layouts.stack = Some((|| {
            // The assumed `No.` and `Image!Function` columns are optional.
            // Link by timestamp and TID, and resolve the module by address.
            let [time, tid, address] = layout(header, STACK, [
                &["TimeStamp"], &["ThreadID", "ThreadId", "TID", "StackThread"], &["Address", "InstructionPointer", "FrameAddress"],
            ])?;
            // Some layouts distinguish the linked sample time from the
            // frame row's own time. Use that field when the dump names it.
            let link = column(header, STACK, &["EventTimeStamp", "EventTimestamp"])?.unwrap_or(time);
            Ok([time, tid, address, link])
        })());
        self.layouts.ready = Some(layout(header, READY, [
            &["TimeStamp"], &["TThreadId", "TThreadID", "Readied TID", "TargetThreadId", "Rdy TID"], &["Readying Process Name ( PID)", PROCESS],
        ]));
        if self.temporal {
            self.layouts.switch = Some(layout(header, "CSwitch", [
                &["OldState", "OldThreadState", "Old Thread State"], &["Old TID"], &["New TID"],
            ]));
            match column(header, "CSwitch", &["OldWaitReason", "OldThreadWaitReason", "WaitReason", "Wait Reason"]) {
                Ok(reason) => self.layouts.wait_reason = reason,
                Err(e) => { self.errors.insert(e); }
            }
        }
        // The test trace of 2026-12-11 has `InDPC`: "InDPC" or empty.
        match column(header, READY, &["Readying Context", "InDPC"]) {
            Ok(context) => self.layouts.ready_context = context,
            Err(e) => { self.errors.insert(e); }
        }
        // Candidate only. The first 30 s dump must establish what the flags mean.
        self.layouts.ready_flags = column(header, READY, &["Flags", "Readying Flags"]).ok().flatten();
        for &event in IMAGE_EVENTS {
            if has(event) {
                let columns = (|| {
                    let time = required(header, event, &["TimeStamp"])?;
                    let process = required(header, event, &[PROCESS])?;
                    let base = required(header, event, &["ImageBase", "BaseAddress", "BaseAddr"])?;
                    // I-DCStart and I-DCEnd are assumed to be snapshots of loaded images.
                    let load = if event.ends_with("Unload") || event == "I-End" {
                        None
                    } else {
                        let extent = match column(header, event, &["ImageSize", "Size"])? {
                            Some(size) => Extent::Size(size),
                            None => Extent::End(required(header, event, &["EndAddr", "EndAddress", "ImageSize"])?),
                        };
                        Some((extent, required(header, event, &["FileName", "ImageFileName", "Image Name"])?))
                    };
                    Ok(ImageColumns { time, process, base, load })
                })();
                self.layouts.image.insert(event, columns);
            }
        }
        for event in ["T-Start", "T-End"] {
            if let Ok(Some(tid)) = column(header, event, &["ThreadID"]) {
                self.layouts.thread.insert(event, tid);
            }
        }
        if self.counter.is_some() {
            self.layouts.created = Some(column(header, "P-Start", &["CreateTime", "CreationTime", "CreateTime (FILETIME)"]));
        }
    }

    pub(crate) fn process_start(&mut self, inst: usize, fields: &[&str]) {
        if let Some(Ok(Some(created))) = &self.layouts.created {
            if let Some(filetime) = number(fields, *created) {
                self.creation.insert(inst, filetime);
            }
        }
    }

    pub(crate) fn raw(&mut self, c: &Counts, event: &str, f: &[&str]) {
        match event {
            SAMPLE => {
                self.seen.insert(SAMPLE);
                match self.layouts.sample.as_ref().unwrap().as_ref().copied() {
                    Ok(SampleColumns { time, tid, ip, process, count }) => {
                        self.invalid_sample_count |= count.is_some_and(|i| number(f, i) != Some(1));
                        if let (Some(ts), Some(tid), Some(ip), Some((name, pid))) =
                            (number(f, time), number(f, tid), number(f, ip), get(f, Some(process)).and_then(proc_field))
                        {
                            self.sample(ts, tid, Owner::of(c, pid, &name), ip);
                        } else {
                            *self.malformed.entry(SAMPLE).or_default() += 1;
                        }
                    }
                    Err(e) => { self.errors.insert(e.clone()); }
                }
            }
            STACK => {
                self.seen.insert(STACK);
                match self.layouts.stack.as_ref().unwrap().as_ref().copied() {
                    Ok([time, tid, address, link]) => {
                        if let (Some(ts), Some(tid), Some(addr)) = (number(f, link), number(f, tid), number(f, address)) {
                            let row_ts = number(f, time).unwrap_or(ts);
                            self.advance(row_ts);
                            match self.sample_keys.get(&(ts, tid)).copied() {
                                Some(Some(i)) => self.attach(i, addr, ts, row_ts),
                                // The sample may still follow at this
                                // timestamp: keep the frame until it does or
                                // the dump moves past it (review of 2026-12-11).
                                None if ts >= self.frame_clock => {
                                    self.waiting_frames.entry((ts, tid)).or_default().push((row_ts, addr));
                                }
                                _ => self.unattached(row_ts, 1),
                            }
                        } else {
                            *self.malformed.entry(STACK).or_default() += 1;
                            if let Some(ts) = number(f, time) {
                                self.unattached(ts, 1);
                            } else {
                                self.unattached += 1;
                            }
                        }
                    }
                    Err(e) => { self.errors.insert(e.clone()); }
                }
            }
            READY => {
                self.seen.insert(READY);
                match self.layouts.ready.as_ref().unwrap().as_ref().copied() {
                    Ok(columns) => self.ready(c, f, columns),
                    Err(e) => { self.errors.insert(e.clone()); }
                }
            }
            "CSwitch" => self.switch_rows_seen = true,
            "T-Start" | "T-End" if self.temporal => {
                if let Some(tid) = self.layouts.thread.get(event).and_then(|&i| number(f, i)) {
                    self.abandoned_waits += u64::from(self.pending.remove(&tid).is_some());
                }
            }
            _ if IMAGE_EVENTS.contains(&event) && self.temporal => self.image(c, event, f),
            _ => {}
        }
    }

    fn attach(&mut self, i: usize, addr: u64, link_ts: u64, row_ts: u64) {
        let inst = self.samples[i].owner.inst();
        let module = (kernel(addr), if row_ts == link_ts {
            self.images.module(inst, addr)
        } else {
            self.images.module_at(inst, addr, link_ts)
        });
        let sample = &mut self.samples[i];
        if sample.frames == 0 {
            sample.modules.push((sample.kernel, sample.module));
        }
        sample.frames += 1;
        if !sample.modules.contains(&module) {
            sample.modules.push(module);
        }
    }

    /// Frames kept for a sample at an earlier timestamp can no longer attach.
    fn advance(&mut self, now: u64) {
        if now <= self.frame_clock { return; }
        self.frame_clock = now;
        let stale: Vec<_> = self.waiting_frames.keys().filter(|(ts, _)| *ts < now).copied().collect();
        for key in stale {
            for (row_ts, _) in self.waiting_frames.remove(&key).unwrap() {
                self.unattached(row_ts, 1);
            }
        }
    }

    /// Called once after the last row: frames still kept had no sample.
    pub(crate) fn finish(&mut self) {
        for (_, frames) in std::mem::take(&mut self.waiting_frames) {
            for (row_ts, _) in frames {
                self.unattached(row_ts, 1);
            }
        }
    }

    fn sample(&mut self, ts: u64, tid: u64, owner: Owner, ip: u64) {
        self.advance(ts);
        let link = (ts, tid);
        let ambiguous = if let Some(previous) = self.sample_keys.insert(link, Some(self.samples.len())) {
            // Multiple samples with this linkage cannot be told apart.
            self.sample_keys.insert(link, None);
            if let Some(i) = previous {
                let old = &mut self.samples[i];
                let frames = std::mem::take(&mut old.frames);
                old.modules.clear();
                old.ambiguous = true;
                self.unattached(ts, frames);
            }
            true
        } else {
            false
        };
        self.samples.push(Sample {
            ts, kernel: kernel(ip), module: self.images.module(owner.inst(), ip), owner, modules: Vec::new(), frames: 0, ambiguous,
        });
        if let Some(frames) = self.waiting_frames.remove(&link) {
            // A kept frame belongs to the first sample with this key.
            let i = self.samples.len() - 1;
            for (row_ts, addr) in frames {
                self.attach(i, addr, ts, row_ts);
            }
        }
    }

    fn unattached(&mut self, ts: u64, count: u64) {
        self.unattached += count;
        if self.counter.is_some() {
            self.unattached_times.extend(std::iter::repeat(ts).take(count as usize));
        }
    }

    fn image(&mut self, c: &Counts, event: &str, f: &[&str]) {
        let Some(columns) = self.layouts.image.get(event) else {
            self.image_errors.insert(format!("{event} has no '{PROCESS}' column"));
            return;
        };
        let columns = match columns {
            Ok(columns) => columns,
            Err(e) => { self.image_errors.insert(e.clone()); return; }
        };
        let inst = get(f, Some(columns.process)).and_then(proc_field).and_then(|(_, pid)| c.current_instance(pid));
        let image = (|| {
            let ts = number(f, columns.time)?;
            let base = number(f, columns.base)?;
            let loaded = match columns.load {
                Some((extent, name)) => {
                    let size = match extent {
                        Extent::Size(size) => number(f, size)?,
                        Extent::End(end) => number(f, end)?.checked_sub(base)?,
                    };
                    if size == 0 { return None; }
                    Some((size, get(f, Some(name))?))
                }
                None => None,
            };
            Some((ts, base, loaded))
        })();
        if let Some((ts, base, loaded)) = image {
            let rundown = event.contains("DC");
            self.images.update(inst, base, loaded, ts, rundown);
        } else {
            *self.malformed.entry("Image").or_default() += 1;
        }
    }

    fn ready(&mut self, c: &Counts, f: &[&str], [time, target, process]: [usize; 3]) {
        let (Some(ts), Some(tid)) = (number(f, time), number(f, target)) else {
            *self.malformed.entry(READY).or_default() += 1;
            return;
        };
        let Some(wait) = self.pending.get_mut(&tid) else { return };
        if ts < wait.start || wait.ready.is_some() {
            return;
        }
        let context = get(f, self.layouts.ready_context);
        let process = get(f, Some(process));
        let interrupt = |name| matches!(name, "DPC" | "InDPC" | "Interrupt" | "ISR");
        let readier = if context.is_some_and(interrupt) || process.is_some_and(interrupt) {
            Readier::Interrupt
        } else if let Some((name, pid)) = process.and_then(proc_field) {
            Readier::Process(Owner::of(c, pid, &name))
        } else {
            Readier::Unknown
        };
        wait.ready = Some((ts, readier));
    }

    pub(crate) fn switch(&mut self, c: &Counts, f: &[&str], ts: u64,
        (old, ot): (u64, u64), (new, inst, nt): (u64, usize, u64))
    {
        let Some(Ok([state, _, _])) = self.layouts.switch.as_ref() else { return };
        if old != 0 {
            // A running thread can retain a stale wait when same-time
            // switches are printed in the opposite order.
            self.abandoned_waits += u64::from(self.pending.remove(&ot).is_some());
        }
        if new != 0 {
            if let Some(out) = self.pending.remove(&nt) {
                // A first switch-out can precede any known instance (for
                // example, a missing rundown). Reject a fresh P-Start as
                // the return of that old thread.
                let same_instance = out.inst.map_or_else(
                    || out.pid == new && c.insts[inst].start_us.is_none(),
                    |old_inst| old_inst == inst,
                );
                if same_instance && out.start <= ts {
                    self.waits.push(Wait { out, inst, end: ts });
                } else {
                    self.abandoned_waits += 1;
                }
            }
        }
        if old == 0 { return; }
        let Some(state) = get(f, Some(*state)) else {
            *self.malformed.entry("CSwitch wait state").or_default() += 1;
            self.undecoded_states += 1;
            return;
        };
        // Windows KTHREAD_STATE Waiting is 5. A preemption (Ready) does
        // not begin a blocking wait, even if a reason column is present.
        if matches!(state, "Waiting" | "Wait") || integer(state) == Some(5) {
            let reason = get(f, self.layouts.wait_reason).map(|name| {
                let next = self.reasons.len();
                *self.reasons.entry(name.to_string()).or_insert(next)
            });
            let out = PendingWait { inst: c.current_instance(old), pid: old, start: ts, reason, ready: None };
            self.pending.insert(ot, out);
            self.decoded_states += 1;
        } else if !matches!(integer(state), Some(0..=9)) && !matches!(state, "Initialized" | "Ready" | "Running" |
            "Standby" | "Terminated" | "Transition" | "DeferredReady" | "GateWait" | "WaitingForProcessInSwap")
        {
            *self.malformed.entry("CSwitch wait state").or_default() += 1;
            self.undecoded_states += 1;
        } else {
            self.decoded_states += 1;
        }
    }

    pub(crate) fn cpu(&mut self, inst: usize, start: u64, end: u64) {
        if self.temporal || self.counter.is_some() {
            self.cpu.push((inst, start, end));
        }
    }

    pub(crate) fn group(&mut self, g: usize, inst: usize, ts: u64, event: &str, function: Option<&str>) {
        if self.temporal {
            if let Some(i) = ROOT_GROUPS.iter().position(|&group| group == g) {
                self.root_groups.entry(inst).or_default()[i].push(ts);
            }
        }
        if self.counter.is_some() {
            self.window_rows.groups[g].push(ts);
            if etw::is_file_group(g) {
                record_time(&mut self.window_rows.file_ops, event, ts);
            } else if event == "SysCallEnter" {
                let module = function.unwrap_or("?").split('!').next().unwrap_or("?");
                record_time(&mut self.window_rows.syscall_modules, basename(module), ts);
            }
        }
    }

    pub(crate) fn switch_count(&mut self, ts: u64, non_idle: bool, cross: bool) {
        if self.counter.is_some() {
            if non_idle { self.window_rows.switches.push(ts); }
            if cross { self.window_rows.cross.push(ts); }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Class { Tree, Defender, System, Idle, Rest }

impl Class {
    const ALL: [Self; 5] = [Self::Tree, Self::Defender, Self::System, Self::Idle, Self::Rest];

    fn of(inst: usize, c: &Counts, tree: Option<&BTreeSet<usize>>) -> Self {
        if tree.is_some_and(|tree| tree.contains(&inst)) {
            return Self::Tree;
        }
        Self::by_pid(c.insts[inst].pid, &c.insts[inst].name)
    }

    /// A pid without an instance is never part of a tree.
    fn of_owner(owner: &Owner, c: &Counts, tree: Option<&BTreeSet<usize>>) -> Self {
        match owner {
            Owner::Inst(k) => Self::of(*k, c, tree),
            Owner::Pid(pid, name) => Self::by_pid(*pid, name),
        }
    }

    fn by_pid(pid: u64, name: &str) -> Self {
        match pid {
            0 => Self::Idle,
            4 => Self::System,
            _ if basename(name).eq_ignore_ascii_case("MsMpEng.exe") => Self::Defender,
            _ => Self::Rest,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Defender => "MsMpEng.exe",
            Self::System => "System",
            Self::Idle => "Idle",
            Self::Rest => "rest",
        }
    }
}

const READIER_LABELS: [&str; 6] = ["tree", "MsMpEng.exe", "System", "Idle/interrupt or DPC", "rest", "unknown"];

#[derive(Default)]
struct WaitTotal {
    intervals: u64,
    waiting: u64,
    ready: u64,
}

impl WaitTotal {
    fn add(&mut self, waiting: u64, ready: u64) {
        self.intervals += 1;
        self.waiting += waiting;
        self.ready += ready;
    }

    fn line(&self, label: &str) -> String {
        format!("{label}: {} intervals, {} us waiting, {} us ready", self.intervals, self.waiting, self.ready)
    }
}

fn ranked<K: Ord>(counts: &BTreeMap<K, u64>) -> Vec<(&K, &u64)> {
    let mut rows: Vec<_> = counts.iter().collect();
    rows.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    rows
}

#[derive(Clone, Copy)]
struct Scope<'a> {
    c: &'a Counts,
    tree: Option<&'a BTreeSet<usize>>,
    class: Option<Class>,
    span: Span,
    prefix: &'a str,
}

impl Scope<'_> {
    fn includes(self, inst: usize) -> bool {
        self.class.map_or(true, |class| class == Class::of(inst, self.c, self.tree))
    }

    fn includes_owner(self, owner: &Owner) -> bool {
        self.class.map_or(true, |class| class == Class::of_owner(owner, self.c, self.tree))
    }

    fn label(self) -> &'static str {
        self.class.map_or("whole machine", Class::label)
    }
}

fn full_scope<'a>(c: &'a Counts, tree: Option<&'a BTreeSet<usize>>) -> Scope<'a> {
    Scope { c, tree, class: None, span: Span::closed(0, c.last_us), prefix: "" }
}

impl Profile {
    fn valid_samples(&self) -> bool {
        self.seen.contains(SAMPLE) && matches!(&self.layouts.sample, Some(Ok(_))) && !self.invalid_sample_count
    }

    fn valid_stacks(&self) -> bool {
        !self.seen.contains(STACK) || matches!(&self.layouts.stack, Some(Ok(_)))
    }

    fn valid_waits(&self) -> bool {
        // Wait totals need at least one decoded non-idle switch-out; an
        // undecodable state is not a measured zero (review of 2026-12-11).
        self.seen.contains(READY) && matches!(&self.layouts.ready, Some(Ok(_))) && self.decoded_states > 0
    }

    fn wait_notes(&self, lines: &mut Vec<String>) {
        if !self.seen.contains(READY) {
            lines.push("waits unavailable: no ReadyThread rows (DISPATCHER not traced)".into());
        } else if let Some(Err(e)) = &self.layouts.switch {
            lines.push(e.clone());
        } else if !self.switch_rows_seen {
            lines.push("waits unavailable: no CSwitch rows in the trace".into());
        } else if self.decoded_states == 0 {
            lines.push("waits unavailable: no decodable wait state on any non-idle switch-out".into());
        }
        if self.valid_waits() {
            if self.undecoded_states > 0 {
                lines.push(format!("waits partial: {} non-idle switch-outs with an undecodable wait state are left out of every wait total", self.undecoded_states));
            }
            if self.layouts.ready_context.is_none() {
                let flags = if self.layouts.ready_flags.is_some() {
                    "; the flags column is an assumed candidate and remains undecoded"
                } else {
                    ""
                };
                lines.push(format!("wait attribution caveat: waits readied from a DPC or interrupt are charged to the interrupted process (the readying-context column is not in this dump{flags})"));
            }
            if self.layouts.wait_reason.is_none() {
                lines.push("wait reasons unavailable (no wait-reason column)".into());
            }
        }
    }

    fn sample_lines(&self, scope: Scope<'_>, lines: &mut Vec<String>) {
        if !self.valid_samples() { return; }
        let attribute_modules = scope.class == Some(Class::Tree)
            && !self.images.names.is_empty() && self.image_errors.is_empty();
        let valid_stacks = self.valid_stacks();
        let label = scope.label();
        let prefix = scope.prefix;
        let mut kernel_samples = 0;
        let mut user_samples = 0;
        let mut without_stack = 0;
        let mut ambiguous = 0;
        let mut stacked_samples = 0;
        let mut stacked_kernel_samples = 0;
        let mut exclusive = BTreeMap::new();
        let mut inclusive_kernel = BTreeMap::new();
        let mut inclusive_kernel_ip = BTreeMap::new();
        let mut inclusive_user = BTreeMap::new();
        for sample in self.samples.iter().filter(|s| scope.span.contains(s.ts) && scope.includes_owner(&s.owner)) {
            if sample.kernel { kernel_samples += 1; } else { user_samples += 1; }
            if sample.ambiguous {
                ambiguous += 1;
            } else if sample.frames == 0 {
                without_stack += 1;
            }
            if !attribute_modules { continue; }
            if sample.kernel {
                *exclusive.entry(sample.module).or_insert(0) += 1;
            }
            if !valid_stacks || sample.frames == 0 { continue; }
            stacked_samples += 1;
            stacked_kernel_samples += u64::from(sample.kernel);
            for &(in_kernel, module) in &sample.modules {
                if in_kernel {
                    *inclusive_kernel.entry(module).or_insert(0) += 1;
                    if sample.kernel { *inclusive_kernel_ip.entry(module).or_insert(0) += 1; }
                } else {
                    *inclusive_user.entry(module).or_insert(0) += 1;
                }
            }
        }
        lines.push(format!("{prefix}SampledProfile {label}: {kernel_samples} kernel, {user_samples} user"));
        if valid_stacks {
            lines.push(format!("{prefix}SampledProfile {label}: {without_stack} samples without a stack"));
            if ambiguous > 0 {
                lines.push(format!("{prefix}SampledProfile {label}: {ambiguous} samples with ambiguous linkage"));
            }
        }
        if !attribute_modules || kernel_samples + user_samples == 0 { return; }
        if valid_stacks {
            lines.push(format!("{prefix}tree inclusive module denominators: {stacked_samples} samples with a stack, {stacked_kernel_samples} kernel samples with a stack"));
        }
        let mut modules = |kind, counts: &BTreeMap<Option<usize>, u64>, den: u64, top| {
            let mut rows = ranked(counts);
            rows.retain(|(id, _)| id.is_some());
            for (&id, &n) in rows.into_iter().take(top) {
                let name = &self.images.names[id.unwrap()];
                lines.push(format!("{prefix}tree {kind} {name}: {n} ({:.1} %)", 100.0 * n as f64 / den as f64));
            }
            if let Some(n) = counts.get(&None) {
                lines.push(format!("{prefix}tree {kind} (unmapped): {n} ({:.1} %)", 100.0 * *n as f64 / den as f64));
            }
        };
        modules("kernel IP (exclusive)", &exclusive, kernel_samples, 10);
        modules("kernel stack module (inclusive)", &inclusive_kernel, stacked_samples, usize::MAX);
        modules("kernel stack module in kernel samples (inclusive)", &inclusive_kernel_ip, stacked_kernel_samples, usize::MAX);
        modules("user stack module (inclusive)", &inclusive_user, stacked_samples, 10);
    }

    fn wait_lines(&self, scope: Scope<'_>, lines: &mut Vec<String>) {
        if !self.valid_waits() { return; }
        let mut all = WaitTotal::default();
        let mut by_readier: [WaitTotal; READIER_LABELS.len()] = Default::default();
        let mut other = BTreeMap::new();
        let mut reasons = BTreeMap::<usize, WaitTotal>::new();
        let mut without_ready = 0;
        for wait in self.waits.iter().filter(|w| scope.includes(w.inst)) {
            if scope.span.overlap(wait.out.start, wait.end) == 0
                && !(wait.out.start == wait.end && scope.span.contains(wait.end))
            { continue; }
            let (readied, by) = wait.out.ready.clone().filter(|(ts, _)| *ts <= wait.end).unwrap_or_else(|| {
                without_ready += 1;
                (wait.end, Readier::Unknown)
            });
            let waiting = scope.span.overlap(wait.out.start, readied);
            let ready = scope.span.overlap(readied, wait.end);
            let class = match by {
                Readier::Interrupt => 3,
                Readier::Unknown => 5,
                Readier::Process(owner) => match Class::of_owner(&owner, scope.c, scope.tree) {
                    Class::Tree => 0,
                    Class::Defender => 1,
                    Class::System => 2,
                    Class::Idle => 3,
                    Class::Rest => {
                        if waiting > 0 {
                            *other.entry(basename(owner.name(scope.c)).to_string()).or_insert(0) += waiting;
                        }
                        4
                    }
                },
            };
            all.add(waiting, ready);
            by_readier[class].add(waiting, ready);
            if let Some(reason) = wait.out.reason {
                reasons.entry(reason).or_default().add(waiting, ready);
            }
        }
        let prefix = scope.prefix;
        let label = scope.label();
        lines.push(all.line(&format!("{prefix}waits {label}")));
        lines.push(format!("{prefix}waits {label}: {without_ready} intervals without a ReadyThread"));
        for (readier, total) in READIER_LABELS.into_iter().zip(by_readier).filter(|(_, t)| t.intervals > 0) {
            lines.push(total.line(&format!("{prefix}waits {label}, readied by {readier}")));
        }
        if scope.class == Some(Class::Tree) {
            for (name, time) in ranked(&other).into_iter().take(10) {
                lines.push(format!("{prefix}{label} other readying process {name}: {time} us waiting"));
            }
        }
        for (reason, id) in &self.reasons {
            if let Some(total) = reasons.get(id) {
                lines.push(total.line(&format!("{prefix}{label} wait reason {reason}")));
            }
        }
    }

    fn machine_lines(&self, scope: Scope<'_>, lines: &mut Vec<String>) {
        for class in std::iter::once(None).chain(Class::ALL.into_iter().map(Some)) {
            if class == Some(Class::Tree) && scope.tree.is_none() { continue; }
            let scope = Scope { class, ..scope };
            self.sample_lines(scope, lines);
            self.wait_lines(scope, lines);
        }
    }

    fn lifetime_lines(&self, full: Scope<'_>, root: Option<&Inst>, lines: &mut Vec<String>) {
        let Some(root) = root else {
            lines.push("root lifetime split unavailable: select a single root".into());
            return;
        };
        let Some(end) = root.end_us else {
            lines.push("root lifetime split unavailable: root has no end in the trace".into());
            return;
        };
        let Some(start) = root.start_us else {
            lines.push("root lifetime split unavailable: root has no start in the trace".into());
            return;
        };
        for (label, span) in [
            ("within root lifetime", Span::closed(start, end)),
            ("after root end", Span { start: end, end: full.span.end, exclude_start: true }),
        ] {
            let scope = Scope { class: Some(Class::Tree), span, ..full };
            let mut counts = [0; ROOT_GROUPS.len()];
            for (_, by_group) in self.root_groups.iter().filter(|(k, _)| scope.includes(**k)) {
                for (n, times) in counts.iter_mut().zip(by_group) { *n += count_in(times, span); }
            }
            let [syscalls, requests, ..] = counts;
            let syscalls = if full.c.by_inst.keys().any(|(g, _)| *g == 0) {
                format!("{syscalls} system calls")
            } else {
                "system calls unavailable (not traced)".into()
            };
            let cpu = if full.c.oncpu_available {
                let cpu: u64 = self.cpu.iter().filter(|(k, _, _)| scope.includes(*k))
                    .map(|&(_, start, end)| span.overlap(start, end)).sum();
                format!("{cpu} us scheduled CPU")
            } else {
                "scheduled CPU unavailable".into()
            };
            let requests_label = GROUPS[FILE_REQ].0;
            lines.push(format!("{label}: {syscalls}, {requests} {requests_label}, {cpu}"));
            for (&group, n) in ROOT_GROUPS[2..].iter().zip(&counts[2..]) {
                lines.push(format!("{label}: {n} {}", GROUPS[group].0));
            }
            let prefix = format!("{label} ");
            let scope = Scope { prefix: &prefix, ..scope };
            self.sample_lines(scope, lines);
            // The scanner over the same interval as the tree (review of
            // 2026-12-11): its samples outside the build are not counted here.
            self.sample_lines(Scope { class: Some(Class::Defender), ..scope }, lines);
            self.wait_lines(scope, lines);
        }
    }

    pub(crate) fn window_lines(&self, c: &Counts, tree: Option<&BTreeSet<usize>>) -> Result<Vec<String>, String> {
        let Some(spec) = &self.counter else { return Ok(Vec::new()) };
        let full = full_scope(c, tree);
        let has_created = match &self.layouts.created {
            Some(Ok(position)) => position.is_some(),
            Some(Err(e)) => return Err(format!("counter window unavailable: {e}")),
            None => false,
        };
        let span = spec.span(full.c, has_created, &self.creation).map_err(|e| format!("counter window unavailable: {e}"))?;
        let mut lines = Vec::new();
        lines.extend(spec.flagged.iter().map(|f| format!("counter window FLAGGED: {f}")));
        lines.extend(spec.notes.iter().map(|n| format!("counter window NOTE: {n}")));
        lines.push(format!("counter window in trace time: {}-{} us", span.start, span.end));
        if span.start < c.first_us.unwrap_or(0) || span.end > full.span.end {
            lines.push("counter window extends outside the first or last event; counts cover the observed portion".into());
        }
        let prefix = "counter window whole machine";
        for (g, (label, _)) in GROUPS.iter().enumerate() {
            let times = &self.window_rows.groups[g];
            if g == 0 && times.is_empty() {
                lines.push(format!("{prefix} {label}: unavailable (not traced)"));
            } else {
                lines.push(format!("{prefix} {label}: {}", count_in(times, span)));
            }
        }
        for (event, times) in &self.window_rows.file_ops {
            let group = etw::group_of(event).unwrap();
            let label = GROUPS[group].0;
            let op = event.trim_start_matches("FileIo");
            lines.push(format!("{prefix} {label} {op}: {}", count_in(times, span)));
        }
        for (module, times) in &self.window_rows.syscall_modules {
            lines.push(format!("{prefix} system calls into {module}: {}", count_in(times, span)));
        }
        lines.push(format!("{prefix} context switches in (observation): {}", count_in(&self.window_rows.switches, span)));
        lines.push(format!("{prefix} context switches from another process: {}", count_in(&self.window_rows.cross, span)));
        if full.c.oncpu_available {
            let cpu: u64 = self.cpu.iter().map(|&(_, start, end)| span.overlap(start, end)).sum();
            lines.push(format!("{prefix} scheduled CPU, idle excluded: {cpu} us"));
        }
        let window = Scope { span, prefix: "counter window ", ..full };
        for class in std::iter::once(None).chain(Class::ALL.into_iter().map(Some)) {
            if class == Some(Class::Tree) && tree.is_none() { continue; }
            self.sample_lines(Scope { class, ..window }, &mut lines);
        }
        if self.seen.contains(STACK) && self.valid_stacks() {
            lines.push(format!("counter window Stack whole machine: {} unattached frame rows with timestamps", count_in(&self.unattached_times, span)));
        }
        if !self.seen.is_empty() { self.wait_lines(window, &mut lines); }
        Ok(lines)
    }

    pub(crate) fn lines(&self, c: &Counts, tree: Option<&BTreeSet<usize>>, root: Option<usize>) -> Vec<String> {
        let mut lines = Vec::new();
        let full = full_scope(c, tree);
        if self.lifetime || !self.seen.is_empty() {
            self.wait_notes(&mut lines);
        }
        if !self.seen.is_empty() {
            lines.extend(self.errors.iter().cloned());
            if self.seen.contains(SAMPLE) || self.seen.contains(STACK) {
                lines.extend(self.image_errors.iter().cloned());
            }
            for (event, n) in &self.malformed {
                lines.push(format!("{event}: {n} malformed rows in profile/wait input"));
            }
            if self.invalid_sample_count {
                lines.push("SampledProfile unavailable: every Count must equal 1".into());
            }
            if self.valid_samples() && !self.samples.is_empty() {
                if self.layouts.image.is_empty() {
                    lines.push("modules unavailable: no recognized image-load event in the dump header (e.g. ImageLoad or I-Start)".into());
                } else if self.images.names.is_empty() {
                    lines.push("modules unavailable: no images mapped from image-load rows (e.g. ImageLoad or I-Start)".into());
                }
            }
            self.machine_lines(full, &mut lines);
            if self.seen.contains(STACK) && self.valid_stacks() {
                lines.push(format!("Stack whole machine: {} unattached frame rows", self.unattached));
            }
            if self.valid_waits() {
                lines.push(format!("waits whole machine: {} intervals still open at trace end, {} discarded at thread reuse or an inconsistent switch", self.pending.len(), self.abandoned_waits));
            }
        }
        if self.lifetime || (tree.is_some() && self.temporal && !self.seen.is_empty()) {
            self.lifetime_lines(full, root.map(|k| &c.insts[k]), &mut lines);
        }
        lines
    }
}

#[cfg(test)]
pub(crate) fn fixture_lines(dump: &str, tree: bool, lifetime: bool, counter: Option<&str>) -> Vec<String> {
    fixture_with(dump, tree, lifetime, counter.map(|csv| CounterWindow::from_csv(csv, false).unwrap()))
}

#[cfg(test)]
pub(crate) fn fixture_with(dump: &str, tree: bool, lifetime: bool, counter: Option<CounterWindow>) -> Vec<String> {
    let mut profile = Profile::new(lifetime, counter);
    let (_, c) = etw::read_observed(dump.as_bytes(), &mut profile).unwrap();
    let root = tree.then(|| etw::root_by_start(&c, 10, 99).unwrap());
    let set = root.map(|r| etw::tree(&c, &[r].into()));
    let mut lines = profile.lines(&c, set.as_ref(), root);
    match profile.window_lines(&c, set.as_ref()) {
        Ok(window) => lines.extend(window),
        Err(e) => lines.push(e),
    }
    lines
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
