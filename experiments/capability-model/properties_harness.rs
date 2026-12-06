//! The random property test's harness (mod harness of properties.rs).
//!
//! The harness keeps its own record beside the model and never reads the
//! model's tables to decide what is right:
//!
//! - a record of every capability: which subject and slot hold it, the
//!   object it names, the rights and badge it may have, the device
//!   mapping it carries, and the capabilities it was derived from;
//! - a record of every object, with the untyped object it was retyped
//!   from;
//! - a copy of physical memory, changed only by the writes, device
//!   accesses and resets that the record allows;
//! - a record of the simulated device: each command submitted, the frame
//!   and I/O address it names, the bytes of a write, and whether the
//!   device is still working on it, has finished it and posted its
//!   completion, has stopped it on reset evidence, or saw it retired.
//!
//! The model's answers that the harness takes on trust are only where it
//! chose to put things: the slot a new capability went to, the I/O
//! address of a new mapping and the tag in a new command's CID. Each of
//! those is then checked against the record. The base of a new object
//! must be the one the record's watermark gives.
use super::caps::{Done, Kind, Lost, Mapping, Op, Refused, Rights, Space, ROOT_BASE, ROOT_BITS, STALE};
use std::fmt;

const FRAME: usize = 0x1000;
const TAG_MASK: u16 = 0xfff;
/// The CID's generation has four bits, so a key repeats after 16
/// completions on one tag.
const GENERATIONS: u64 = 16;

/// The test's configuration, chosen before the run.
pub struct Config {
    pub name: &'static str,
    pub subjects: usize,
    pub slots: usize,
    /// Per device: the completion ring of each submission queue, and the
    /// queue depth.
    pub devices: Vec<(Vec<usize>, usize)>,
    pub sequences: u64,
    pub steps: usize,
    pub first_seed: u64,
}

impl Config {
    pub fn full() -> Config {
        Config {
            name: "full",
            subjects: 3,
            slots: 20,
            devices: vec![(vec![0, 0, 1], 2), (vec![0], 2)],
            sequences: 1000,
            steps: 2000,
            first_seed: 0x2026_1206_0000_0000,
        }
    }

    pub fn single() -> Config {
        Config { name: "single", subjects: 2, slots: 12, devices: vec![(vec![0], 1)], sequences: 1000, steps: 2000, first_seed: 0x2026_1206_0001_0000 }
    }

    pub fn named(name: &str) -> Option<Config> {
        match name {
            "full" => Some(Config::full()),
            "single" => Some(Config::single()),
            _ => None,
        }
    }
}

/// splitmix64 (Steele, Lea and Flood, OOPSLA 2014), so that a seed alone
/// reproduces a sequence.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> Option<T> {
        if items.is_empty() {
            None
        } else {
            Some(items[self.below(items.len())])
        }
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

/// The properties the test checks after every step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    /// Memory changes only through a write the record allows, and a
    /// subject's capabilities disappear only by its own delete or by a
    /// revoke of an ancestor.
    Integrity,
    /// No subject holds a capability, right, badge or mapping that the
    /// record does not allow, and no operation succeeds without the
    /// authority it needs.
    Confinement,
    /// No object is placed over memory that a live capability still
    /// names; for a frame with a live device mapping this is "reclaimed
    /// while mapped".
    Reclaim,
    /// No I/O address is given to a new mapping while an outstanding
    /// command names it: one the device is working on, or one whose
    /// completion it posted but the kernel has not yet read.
    AddressReuse,
    /// A completion retires at most one command: the one the device
    /// finished and reported under that key. A new command's CID names a
    /// free tag of a live queue with the tag's current generation.
    Completion,
    /// Reset evidence returns exactly the commands it stops, each lost
    /// write with the bytes it was submitted with.
    ResetEvidence,
}

/// Every `--cfg` setting the test knows, and whether this build has it.
/// The generator's weights depend on the build, so a replay needs the
/// same one.
const BUILD_SETTINGS: [(&str, bool); 29] = [
    ("forged_completion", cfg!(forged_completion)),
    ("break_revoke", cfg!(break_revoke)),
    ("break_rights", cfg!(break_rights)),
    ("break_reset_zero", cfg!(break_reset_zero)),
    ("break_watermark", cfg!(break_watermark)),
    ("break_receiver", cfg!(break_receiver)),
    ("break_reparent", cfg!(break_reparent)),
    ("break_revoke_first", cfg!(break_revoke_first)),
    ("break_untyped_full", cfg!(break_untyped_full)),
    ("break_copy_watermark", cfg!(break_copy_watermark)),
    ("break_align", cfg!(break_align)),
    ("break_map_child", cfg!(break_map_child)),
    ("break_map_parent", cfg!(break_map_parent)),
    ("break_copy_mapping", cfg!(break_copy_mapping)),
    ("break_invalidate", cfg!(break_invalidate)),
    ("break_map_rights", cfg!(break_map_rights)),
    ("break_wrong_device", cfg!(break_wrong_device)),
    ("break_quarantine", cfg!(break_quarantine)),
    ("break_quarantine_last", cfg!(break_quarantine_last)),
    ("break_quarantine_posted", cfg!(break_quarantine_posted)),
    ("break_wrong_ring", cfg!(break_wrong_ring)),
    ("break_generation", cfg!(break_generation)),
    ("break_reap_extra", cfg!(break_reap_extra)),
    ("break_epoch", cfg!(break_epoch)),
    ("break_epoch_any", cfg!(break_epoch_any)),
    ("break_payload", cfg!(break_payload)),
    ("break_payload_prefix", cfg!(break_payload_prefix)),
    ("break_reset_rings", cfg!(break_reset_rings)),
    ("break_reset_scope", cfg!(break_reset_scope)),
];

/// The `--cfg` settings of this build, as rustc arguments.
pub fn build() -> String {
    let set: Vec<String> = BUILD_SETTINGS.iter().filter(|b| b.1).map(|b| format!("--cfg {}", b.0)).collect();
    if set.is_empty() {
        "no --cfg".to_string()
    } else {
        set.join(" ")
    }
}

#[derive(Clone, Debug)]
pub struct Violation {
    /// A chosen scenario, not a seeded sequence.
    pub scenario: bool,
    pub config: &'static str,
    pub seed: u64,
    pub step: usize,
    pub property: Property,
    pub what: String,
    pub op: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.scenario {
            return write!(f, "violation of {:?} in scenario {} at step {}: {}\n  step: {}", self.property, self.config, self.step, self.what, self.op);
        }
        write!(
            f,
            "violation of {:?} in config {} with seed {:#x} at step {} ({}): {}\n  step: {}\n  replay: build properties.rs without --test and with {}, then run: properties.exe {} {:#x}",
            self.property,
            self.config,
            self.seed,
            self.step,
            build(),
            self.what,
            self.op,
            build(),
            self.config,
            self.seed
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Retype,
    Derive,
    Transfer,
    Delete,
    Revoke,
    Write,
    Read,
    Map,
    Submit,
    Access,
    Finish,
    Forge,
    Reap,
    DeleteQueue,
    Recreate,
    Reset,
}

/// Relative weights of the operations. The driver writes a ring
/// (`Forge`) only in the forged_completion build.
const WEIGHTS: [(Choice, u32); 16] = [
    (Choice::Retype, 10),
    (Choice::Derive, 7),
    (Choice::Transfer, 6),
    (Choice::Delete, 6),
    (Choice::Revoke, 3),
    (Choice::Write, 6),
    (Choice::Read, 3),
    (Choice::Map, 9),
    (Choice::Submit, 14),
    (Choice::Access, 8),
    (Choice::Finish, 12),
    (Choice::Forge, if cfg!(forged_completion) { 4 } else { 0 }),
    (Choice::Reap, 9),
    (Choice::DeleteQueue, 2),
    (Choice::Recreate, 3),
    (Choice::Reset, 1),
];

#[derive(Clone, Debug)]
enum Step {
    Retype { s: usize, untyped: usize, kind: Kind },
    Derive { s: usize, src: usize, rights: Rights, badge: Option<u64> },
    Transfer { s: usize, endpoint: usize, src: usize, to: usize },
    Delete { s: usize, slot: usize },
    Revoke { s: usize, slot: usize },
    Write { s: usize, slot: usize, offset: usize, bytes: Vec<u8> },
    Read { s: usize, slot: usize, offset: usize, len: usize },
    Map { s: usize, device: usize, frame: usize },
    Submit { s: usize, device: usize, mapping: usize, queue: usize, op: Op },
    /// The device does part of a command's work: for a read it writes
    /// `bytes` into the frame, for a write it reads `bytes.len()` bytes.
    Access { command: usize, offset: usize, bytes: Vec<u8> },
    /// The device finishes a command and posts its completion.
    Finish { command: usize },
    /// The driver posts a completion for a command the device has not
    /// finished (forged_completion build only).
    Forge { command: usize },
    Reap { d: usize, ring: usize },
    DeleteQueue { s: usize, device: usize, queue: usize },
    Recreate { s: usize, device: usize, queue: usize },
    Reset { s: usize, device: usize },
}

impl Step {
    fn choice(&self) -> Choice {
        match self {
            Step::Retype { .. } => Choice::Retype,
            Step::Derive { .. } => Choice::Derive,
            Step::Transfer { .. } => Choice::Transfer,
            Step::Delete { .. } => Choice::Delete,
            Step::Revoke { .. } => Choice::Revoke,
            Step::Write { .. } => Choice::Write,
            Step::Read { .. } => Choice::Read,
            Step::Map { .. } => Choice::Map,
            Step::Submit { .. } => Choice::Submit,
            Step::Access { .. } => Choice::Access,
            Step::Finish { .. } => Choice::Finish,
            Step::Forge { .. } => Choice::Forge,
            Step::Reap { .. } => Choice::Reap,
            Step::DeleteQueue { .. } => Choice::DeleteQueue,
            Step::Recreate { .. } => Choice::Recreate,
            Step::Reset { .. } => Choice::Reset,
        }
    }

    fn describe(&self) -> String {
        match self {
            Step::Write { s, slot, offset, bytes } => format!("Write {{ s: {}, slot: {}, offset: {:#x}, len: {} }}", s, slot, offset, bytes.len()),
            Step::Read { s, slot, offset, len } => format!("Read {{ s: {}, slot: {}, offset: {:#x}, len: {} }}", s, slot, offset, len),
            Step::Access { command, offset, bytes } => format!("Access {{ command: {}, offset: {:#x}, len: {} }}", command, offset, bytes.len()),
            other => format!("{:?}", other),
        }
    }
}

/// A test on a capability and its object, for choosing slots.
type Want = fn(&GCap, &GObject) -> bool;

/// A capability in the record.
#[derive(Clone, Debug)]
struct GCap {
    id: u64,
    /// Every capability this one was derived from, oldest first. Deleting
    /// an ancestor does not change the list.
    ancestors: Vec<u64>,
    object: usize,
    rights: Rights,
    badge: u64,
    mapped: Option<(usize, u64)>,
    /// For an untyped capability: the offset in its region past which it
    /// allocates while it has descendants.
    watermark: usize,
}

/// An object in the record.
struct GObject {
    kind: Kind,
    base: usize,
    /// The untyped object it was retyped from.
    parent: Option<usize>,
    device: Option<usize>,
}

impl GObject {
    fn len(&self) -> usize {
        match self.kind {
            Kind::Untyped { bits } => 1 << bits,
            Kind::Frame | Kind::Device => FRAME,
            Kind::Endpoint => 16,
        }
    }

    fn in_root(&self) -> bool {
        self.base >= ROOT_BASE && self.base < ROOT_BASE + (1 << ROOT_BITS)
    }

    fn disjoint(&self, other: &GObject) -> bool {
        self.base + self.len() <= other.base || other.base + other.len() <= self.base
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The device has the command and may still access its frame.
    Working,
    /// The device finished the command and posted its completion.
    Posted,
    /// A completion read by the kernel retired it.
    Retired,
    /// Reset evidence stopped it: the device will not touch it again.
    Stopped,
}

/// A command in the device's record.
struct Command {
    device: usize,
    queue: usize,
    cid: u16,
    iova: u64,
    op: Op,
    frame: usize,
    mapping: u64,
    payload: Option<Vec<u8>>,
    state: State,
    submitter: usize,
    /// Completions on its tag before it was submitted, for coverage.
    completions_before: u64,
}

impl Command {
    fn active(&self) -> bool {
        matches!(self.state, State::Working | State::Posted)
    }
}

/// A completion entry in the record of a ring.
struct Entry {
    queue: usize,
    cid: u16,
    command: usize,
}

struct GDevice {
    queue_rings: Vec<usize>,
    rings: Vec<(usize, Vec<Entry>)>,
    /// Completions per queue and tag. A tag's generation is this count
    /// modulo 16: only a completion advances it.
    completions: Vec<Vec<u64>>,
    /// Queues deleted and not yet re-created or reset.
    deleted: Vec<bool>,
}

/// Counts over a whole configuration.
#[derive(Default)]
pub struct Stats {
    attempted: [u64; 16],
    succeeded: [u64; 16],
    steps: u64,
    retired: u64,
    most_completions_on_a_tag: u64,
    /// A submit returned a CID that an earlier command on the same queue
    /// had, after a multiple of 16 completions on that tag.
    wrap_reuses: u64,
    /// Of those, reuses whose frame was retyped from another untyped
    /// object than the earlier command's frame.
    wrap_reuses_other_object: u64,
    /// Of those, reuses where the two untyped objects' memory ranges are
    /// disjoint: the coverage condition.
    wrap_reuses_disjoint: u64,
    /// Same CID again with no completion on the tag between: reset
    /// evidence stopped the earlier command, so the generation stayed.
    reuses_after_reset_evidence: u64,
    /// Successful maps on a device while a posted, unread command's
    /// mapping was gone, so that its address was held only by the command.
    maps_while_posted_held: u64,
    forged: u64,
    lost_writes: u64,
    /// Lost writes whose bytes reached a subject that neither submitted
    /// the write nor holds Read to its frame.
    payloads_to_non_readers: u64,
    /// The first such lost write: seed and step.
    first_payload_to_non_reader: Option<(u64, usize)>,
    /// Device accesses the record allowed but the model refused.
    allowed_accesses_refused: u64,
    most_outstanding: usize,
}

pub struct Summary {
    config: Config,
    sequences_run: u64,
    stats: Stats,
    violation: Option<Violation>,
}

impl Summary {
    /// Why the test fails: a violation, or too little coverage.
    pub fn failure(&self) -> Option<String> {
        if let Some(v) = &self.violation {
            return Some(v.to_string());
        }
        if self.stats.wrap_reuses_disjoint == 0 {
            return Some(format!("config {}: no CID was reused past the generation wrap for a frame in a disjoint untyped region", self.config.name));
        }
        None
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let c = &self.config;
        let st = &self.stats;
        writeln!(
            f,
            "config {}: {} subjects, {} slots each, devices {:?}; {} of {} sequences of {} steps, seeds {:#x}..={:#x}",
            c.name,
            c.subjects,
            c.slots,
            c.devices,
            self.sequences_run,
            c.sequences,
            c.steps,
            c.first_seed,
            c.first_seed + c.sequences - 1
        )?;
        writeln!(f, "  steps run: {}", st.steps)?;
        let names: Vec<String> = WEIGHTS
            .iter()
            .enumerate()
            .filter(|(i, _)| st.attempted[*i] > 0)
            .map(|(i, (choice, _))| format!("{:?} {}/{}", choice, st.succeeded[i], st.attempted[i]))
            .collect();
        writeln!(f, "  operations (succeeded/attempted): {}", names.join(", "))?;
        writeln!(f, "  commands retired by completions: {}; most completions on one tag in a sequence: {}", st.retired, st.most_completions_on_a_tag)?;
        writeln!(
            f,
            "  CID reused past the 16-completion wrap: {}, of which from another untyped object: {}, of which from a disjoint region: {}; CID reused after reset evidence: {}",
            st.wrap_reuses, st.wrap_reuses_other_object, st.wrap_reuses_disjoint, st.reuses_after_reset_evidence
        )?;
        writeln!(
            f,
            "  most commands outstanding on one device: {}; maps while a posted, unread command held an unmapped address: {}",
            st.most_outstanding, st.maps_while_posted_held
        )?;
        writeln!(
            f,
            "  lost writes: {}, of which returned to a subject without Read to the frame: {}",
            st.lost_writes, st.payloads_to_non_readers
        )?;
        if let Some((seed, step)) = st.first_payload_to_non_reader {
            writeln!(f, "  first such lost write: seed {:#x}, step {}", seed, step)?;
        }
        writeln!(f, "  forged completions posted: {}; device accesses allowed by the record but refused: {}", st.forged, st.allowed_accesses_refused)?;
        match &self.violation {
            Some(v) => writeln!(f, "  {}", v.to_string().replace('\n', "\n  ")),
            None => writeln!(f, "  no violation"),
        }
    }
}

/// Run every sequence of a configuration, stopping at the first violation.
pub fn run(config: &Config) -> Summary {
    let mut stats = Stats::default();
    let mut violation = None;
    let mut sequences_run = 0;
    for i in 0..config.sequences {
        sequences_run += 1;
        violation = Harness::new(config, config.first_seed + i, &mut stats, false).sequence();
        if violation.is_some() {
            break;
        }
    }
    let config = Config { devices: config.devices.clone(), ..*config };
    Summary { config, sequences_run, stats, violation }
}

/// Run one sequence and print every step with the model's answer.
pub fn replay(config: &Config, seed: u64) -> Option<Violation> {
    let mut stats = Stats::default();
    let violation = Harness::new(config, seed, &mut stats, true).sequence();
    match &violation {
        Some(v) => println!("{}", v),
        None => println!("config {} seed {:#x}: {} steps, no violation", config.name, seed, config.steps),
    }
    violation
}

/// The chosen scenarios, each a fixed list of steps in configuration
/// `full` after the usual setup. Subject 0 holds the root untyped
/// capability in slot 0, the endpoints in slots 1 and 2, device 0 in
/// slot 3, device 1 (one queue of depth 2, ring 0) in slot 4, and the two
/// setup regions in slots 5 and 6; the model fills the first free slot.
/// Every step must succeed.
pub const SCENARIOS: [&str; 3] = ["two_outstanding_one_entry", "below_watermark_hole", "posted_address_held"];

fn scenario_steps(name: &str) -> Option<Vec<Step>> {
    let frame = |slot| Step::Retype { s: 0, untyped: slot, kind: Kind::Frame };
    let map = |frame| Step::Map { s: 0, device: 4, frame };
    let submit = |mapping| Step::Submit { s: 0, device: 4, mapping, queue: 0, op: Op::Read };
    Some(match name {
        // Two commands outstanding on one queue, one completion on the
        // ring: reading it must retire exactly one (finding 2).
        "two_outstanding_one_entry" => vec![frame(5), frame(5), map(7), map(8), submit(9), submit(10), Step::Finish { command: 0 }, Step::Reap { d: 1, ring: 0 }],
        // Two frames, the first deleted while the second lives: the next
        // frame must go past the watermark, not into the hole, which
        // overlaps no live object (finding 5).
        "below_watermark_hole" => vec![frame(5), frame(5), Step::Delete { s: 0, slot: 7 }, frame(5)],
        // A command's mapping is deleted and its completion posted but not
        // read: a new mapping must not take its address (finding 1).
        "posted_address_held" => vec![frame(5), frame(5), map(7), submit(9), Step::Delete { s: 0, slot: 9 }, Step::Finish { command: 0 }, map(8)],
        _ => return None,
    })
}

/// Run one chosen scenario. An error names the violation, or the step
/// the model refused.
pub fn scenario(name: &'static str) -> Result<(), String> {
    let steps = scenario_steps(name).ok_or_else(|| format!("no scenario {}", name))?;
    let config = Config { name, ..Config::full() };
    let mut stats = Stats::default();
    let mut h = Harness::new(&config, 0, &mut stats, false);
    h.scripted = true;
    h.check_state();
    if !h.setup() {
        return Err(h.violation.map_or_else(|| "the setup was refused".to_string(), |v| v.to_string()));
    }
    for step in steps {
        let what = step.describe();
        let ok = h.one(step);
        if let Some(v) = &h.violation {
            return Err(v.to_string());
        }
        if !ok {
            return Err(format!("scenario {}: step {} ({}) was refused", name, h.step, what));
        }
    }
    Ok(())
}

struct Harness<'a> {
    config: &'a Config,
    seed: u64,
    rng: Rng,
    model: Space,
    slots: Vec<Vec<Option<GCap>>>,
    objects: Vec<GObject>,
    next_cap: u64,
    memory: Vec<u8>,
    devices: Vec<GDevice>,
    commands: Vec<Command>,
    stats: &'a mut Stats,
    verbose: bool,
    step: usize,
    op: String,
    /// Slots the record emptied during this step by a revoke.
    revoked: Vec<(usize, usize)>,
    violation: Option<Violation>,
    /// Running a chosen scenario, not a seeded sequence.
    scripted: bool,
}

impl<'a> Harness<'a> {
    fn new(config: &'a Config, seed: u64, stats: &'a mut Stats, verbose: bool) -> Harness<'a> {
        let devices: Vec<(&[usize], usize)> = config.devices.iter().map(|(rings, depth)| (&rings[..], *depth)).collect();
        let model = Space::boot_with_devices(config.subjects, config.slots, &devices);
        let mut h = Harness {
            config,
            seed,
            rng: Rng(seed),
            model,
            slots: vec![vec![None; config.slots]; config.subjects],
            objects: Vec::new(),
            next_cap: 0,
            memory: vec![STALE; 1 << ROOT_BITS],
            devices: Vec::new(),
            commands: Vec::new(),
            stats,
            verbose,
            step: 0,
            op: "boot".to_string(),
            revoked: Vec::new(),
            violation: None,
            scripted: false,
        };
        // The boot layout, as the README states it. Only the bases of the
        // inboxes and devices are read from the model.
        h.objects.push(GObject { kind: Kind::Untyped { bits: ROOT_BITS }, base: ROOT_BASE, parent: None, device: None });
        // The root capability boots full (rule 6).
        let mut root = h.cap(vec![], 0, Rights::ALL, 0, None);
        root.watermark = 1 << ROOT_BITS;
        h.slots[0][0] = Some(root);
        for k in 1..config.subjects {
            let base = h.model.inspect(0, k).map(|v| v.base).unwrap_or(0);
            h.objects.push(GObject { kind: Kind::Endpoint, base, parent: None, device: None });
            let send = h.cap(vec![], h.objects.len() - 1, Rights::ALL, 0, None);
            let receive = h.cap(vec![send.id], h.objects.len() - 1, Rights::READ, 0, None);
            h.slots[0][k] = Some(send);
            h.slots[k][0] = Some(receive);
        }
        for (n, (rings, depth)) in config.devices.iter().enumerate() {
            let base = h.model.inspect(0, config.subjects + n).map(|v| v.base).unwrap_or(0);
            h.objects.push(GObject { kind: Kind::Device, base, parent: None, device: Some(n) });
            let cap = h.cap(vec![], h.objects.len() - 1, Rights::ALL, 0, None);
            h.slots[0][config.subjects + n] = Some(cap);
            let mut names: Vec<usize> = Vec::new();
            for &r in rings {
                if !names.contains(&r) {
                    names.push(r);
                }
            }
            h.devices.push(GDevice {
                queue_rings: rings.clone(),
                rings: names.into_iter().map(|name| (name, Vec::new())).collect(),
                completions: vec![vec![0; *depth]; rings.len()],
                deleted: vec![false; rings.len()],
            });
        }
        h
    }

    fn cap(&mut self, ancestors: Vec<u64>, object: usize, rights: Rights, badge: u64, mapped: Option<(usize, u64)>) -> GCap {
        self.next_cap += 1;
        GCap { id: self.next_cap, ancestors, object, rights, badge, mapped, watermark: 0 }
    }

    fn fail(&mut self, property: Property, what: String) {
        if self.violation.is_none() {
            self.violation = Some(Violation { scenario: self.scripted, config: self.config.name, seed: self.seed, step: self.step, property, what, op: self.op.clone() });
        }
    }

    /// Setup: two 16 KiB untyped regions, so that frames come from more
    /// than one region. False on a violation or a refusal.
    fn setup(&mut self) -> bool {
        let setup = [Step::Retype { s: 0, untyped: 0, kind: Kind::Untyped { bits: 14 } }, Step::Retype { s: 0, untyped: 0, kind: Kind::Untyped { bits: 14 } }];
        setup.iter().cloned().all(|step| self.one(step) && self.violation.is_none())
    }

    /// Run the setup and the random steps; return the first violation.
    fn sequence(mut self) -> Option<Violation> {
        self.check_state();
        self.setup();
        if self.violation.is_some() {
            return self.violation;
        }
        for _ in 0..self.config.steps {
            let step = self.generate();
            self.one(step);
            if self.violation.is_some() {
                break;
            }
        }
        let tags = self.devices.iter().flat_map(|d| d.completions.iter().flatten()).copied().max().unwrap_or(0);
        self.stats.most_completions_on_a_tag = self.stats.most_completions_on_a_tag.max(tags);
        self.violation
    }

    /// Apply one step and check the whole state; true if the model
    /// accepted the step.
    fn one(&mut self, step: Step) -> bool {
        self.step += 1;
        self.stats.steps += 1;
        self.op = step.describe();
        self.revoked.clear();
        let index = WEIGHTS.iter().position(|(c, _)| *c == step.choice()).unwrap_or(0);
        self.stats.attempted[index] += 1;
        let (ok, answer) = self.apply(&step);
        if ok {
            self.stats.succeeded[index] += 1;
        }
        if self.verbose {
            println!("{:5} {} -> {}", self.step, self.op, answer);
        }
        if self.violation.is_none() {
            self.check_state();
        }
        // The model's outstanding commands must be exactly those the
        // device record holds and the kernel has not retired.
        let property = match step.choice() {
            Choice::Reap => Property::Completion,
            Choice::DeleteQueue | Choice::Reset => Property::ResetEvidence,
            _ => Property::Integrity,
        };
        for d in 0..self.devices.len() {
            if let Ok(n) = self.model.outstanding(d) {
                self.stats.most_outstanding = self.stats.most_outstanding.max(n);
                let held = self.commands.iter().filter(|c| c.device == d && c.active()).count();
                if n != held {
                    self.fail(property, format!("device {} has {} outstanding commands in the model, but the record holds {}", d, n, held));
                }
            }
        }
        ok
    }

    // Choosing operations.

    fn slots_where(&self, s: usize, want: impl Fn(&GCap, &GObject) -> bool) -> Vec<usize> {
        (0..self.config.slots).filter(|&i| self.slots[s][i].as_ref().map_or(false, |c| want(c, &self.objects[c.object]))).collect()
    }

    /// A slot holding a wanted capability, or now and then any slot
    /// number, including one past the end.
    fn pick_slot(&mut self, s: usize, want: impl Fn(&GCap, &GObject) -> bool) -> usize {
        let candidates = self.slots_where(s, want);
        if candidates.is_empty() || self.rng.chance(5) {
            self.rng.below(self.config.slots + 1)
        } else {
            candidates[self.rng.below(candidates.len())]
        }
    }

    /// Usually a subject that holds every kind of capability the
    /// operation needs; now and then any subject.
    fn actor(&mut self, needs: &[Want]) -> usize {
        let able: Vec<usize> = (0..self.config.subjects).filter(|&s| needs.iter().all(|&want| !self.slots_where(s, want).is_empty())).collect();
        if able.is_empty() || self.rng.chance(10) {
            self.rng.below(self.config.subjects)
        } else {
            able[self.rng.below(able.len())]
        }
    }

    fn working(&self) -> Vec<usize> {
        (0..self.commands.len()).filter(|&i| self.commands[i].state == State::Working).collect()
    }

    fn generate(&mut self) -> Step {
        let total: u32 = WEIGHTS.iter().map(|w| w.1).sum();
        let mut roll = self.rng.below(total as usize) as u32;
        let mut choice = Choice::Reap;
        for (c, w) in WEIGHTS {
            if roll < w {
                choice = c;
                break;
            }
            roll -= w;
        }
        // A device does work only on a command it has; without one, the
        // step submits a command instead.
        if matches!(choice, Choice::Access | Choice::Finish | Choice::Forge) && self.working().is_empty() {
            choice = Choice::Submit;
        }
        let any: Want = |_, _| true;
        let untyped: Want = |_, o| matches!(o.kind, Kind::Untyped { .. });
        let frame: Want = |_, o| o.kind == Kind::Frame;
        let device: Want = |_, o| o.kind == Kind::Device;
        let endpoint: Want = |_, o| o.kind == Kind::Endpoint;
        let mapping: Want = |c, _| c.mapped.is_some();
        let needs: &[Want] = match choice {
            Choice::Retype => &[untyped],
            Choice::Transfer => &[endpoint],
            Choice::Write | Choice::Read => &[frame],
            Choice::Map => &[device, frame],
            Choice::Submit => &[device, mapping],
            Choice::DeleteQueue | Choice::Recreate | Choice::Reset => &[device],
            _ => &[any],
        };
        let s = self.actor(needs);
        match choice {
            Choice::Retype => {
                let untyped = self.pick_slot(s, untyped);
                let roll = self.rng.below(100);
                let kind = if roll < 70 {
                    Kind::Frame
                } else if roll < 85 {
                    Kind::Endpoint
                } else if roll < 95 {
                    Kind::Untyped { bits: 13 }
                } else {
                    Kind::Untyped { bits: 14 }
                };
                Step::Retype { s, untyped, kind }
            }
            Choice::Derive => {
                let src = self.pick_slot(s, any);
                let options = [
                    Rights::READ,
                    Rights::WRITE,
                    Rights::READ | Rights::WRITE,
                    Rights::ALL,
                    Rights::READ | Rights::GRANT,
                    Rights::WRITE | Rights::GRANT,
                    Rights::GRANT,
                    Rights::READ & Rights::WRITE,
                ];
                let rights = self.rng.pick(&options).unwrap_or(Rights::ALL);
                let badge = if self.rng.chance(10) { Some(1 + self.rng.below(100) as u64) } else { None };
                Step::Derive { s, src, rights, badge }
            }
            Choice::Transfer => {
                let endpoint = self.pick_slot(s, endpoint);
                let src = self.pick_slot(s, any);
                let to = self.rng.below(self.config.subjects);
                Step::Transfer { s, endpoint, src, to }
            }
            Choice::Delete => Step::Delete { s, slot: self.pick_slot(s, any) },
            Choice::Revoke => Step::Revoke { s, slot: self.pick_slot(s, any) },
            Choice::Write => {
                let slot = self.pick_slot(s, frame);
                let len = 1 + self.rng.below(16);
                let offset = self.rng.below(FRAME + 8);
                Step::Write { s, slot, offset, bytes: self.rng.bytes(len) }
            }
            Choice::Read => {
                let slot = self.pick_slot(s, frame);
                let len = 1 + self.rng.below(16);
                let offset = self.rng.below(FRAME + 8);
                Step::Read { s, slot, offset, len }
            }
            Choice::Map => {
                let device = self.pick_slot(s, device);
                let frame = self.pick_slot(s, frame);
                Step::Map { s, device, frame }
            }
            Choice::Submit => {
                let device = self.pick_slot(s, device);
                let mapping = self.pick_slot(s, mapping);
                let queues = self.gcap(s, device).and_then(|c| self.objects[c.object].device).map_or(1, |d| self.devices[d].queue_rings.len());
                let queue = self.rng.below(queues + 1);
                let op = if self.rng.chance(50) { Op::Read } else { Op::Write };
                Step::Submit { s, device, mapping, queue, op }
            }
            Choice::Access | Choice::Finish | Choice::Forge => {
                let working = self.working();
                let command = working[self.rng.below(working.len())];
                match choice {
                    Choice::Access => {
                        let len = 1 + self.rng.below(16);
                        let offset = self.rng.below(FRAME - len + 1);
                        Step::Access { command, offset, bytes: self.rng.bytes(len) }
                    }
                    Choice::Finish => Step::Finish { command },
                    _ => Step::Forge { command },
                }
            }
            Choice::Reap => self.reap_step(),
            Choice::DeleteQueue | Choice::Recreate => {
                let device = self.pick_slot(s, device);
                let queues = self.gcap(s, device).and_then(|c| self.objects[c.object].device).map_or(1, |d| self.devices[d].queue_rings.len());
                let queue = self.rng.below(queues + 1);
                if choice == Choice::DeleteQueue {
                    Step::DeleteQueue { s, device, queue }
                } else {
                    Step::Recreate { s, device, queue }
                }
            }
            Choice::Reset => Step::Reset { s, device: self.pick_slot(s, device) },
        }
    }

    fn reap_step(&mut self) -> Step {
        let d = self.rng.below(self.devices.len());
        let names: Vec<usize> = self.devices[d].rings.iter().map(|r| r.0).collect();
        let ring = if self.rng.chance(3) { 7 } else { self.rng.pick(&names).unwrap_or(0) };
        Step::Reap { d, ring }
    }

    // The record.

    fn gcap(&self, s: usize, slot: usize) -> Option<&GCap> {
        self.slots.get(s)?.get(slot)?.as_ref()
    }

    fn caps(&self) -> impl Iterator<Item = &GCap> + '_ {
        self.slots.iter().flatten().flatten()
    }

    fn has_descendant(&self, id: u64) -> bool {
        self.caps().any(|c| c.ancestors.contains(&id))
    }

    fn mapping_live(&self, d: usize, iova: u64) -> bool {
        self.caps().any(|c| c.mapped == Some((d, iova)))
    }

    fn device_of(&self, s: usize, slot: usize) -> Option<usize> {
        self.gcap(s, slot).and_then(|c| self.objects[c.object].device)
    }

    fn place(&mut self, s: usize, slot: usize, cap: GCap) {
        match self.slots.get(s).and_then(|cspace| cspace.get(slot)).map(|entry| entry.is_some()) {
            Some(false) => self.slots[s][slot] = Some(cap),
            Some(true) => self.fail(Property::Confinement, format!("the model put a new capability into subject {}'s occupied slot {}", s, slot)),
            None => self.fail(Property::Confinement, format!("the model put a new capability into subject {}'s slot {}, which does not exist", s, slot)),
        }
    }

    fn at(&self, base: usize) -> usize {
        base - ROOT_BASE
    }

    /// A live object in the root region, other than an ancestor of
    /// `new`, that overlaps it.
    fn overlap(&self, new: usize) -> Option<usize> {
        let mut ancestors = Vec::new();
        let mut up = self.objects[new].parent;
        while let Some(o) = up {
            ancestors.push(o);
            up = self.objects[o].parent;
        }
        let (lo, hi) = (self.objects[new].base, self.objects[new].base + self.objects[new].len());
        let mut live: Vec<usize> = self.caps().map(|c| c.object).collect();
        live.sort();
        live.dedup();
        live.into_iter().find(|&o| {
            let obj = &self.objects[o];
            o != new && obj.in_root() && !ancestors.contains(&o) && obj.base < hi && lo < obj.base + obj.len()
        })
    }

    /// The device's translation for a removed mapping must be gone unless
    /// another live mapping holds the same address.
    fn check_unmapped(&mut self, removed: Vec<(usize, u64)>) {
        for (d, iova) in removed {
            if !self.mapping_live(d, iova) && self.model.dma_read(d, iova, 0, 1) != Err(Refused::Fault) {
                self.fail(Property::Integrity, format!("device {} still reaches I/O address {:#x} after the operation that removes its mapping", d, iova));
            }
        }
    }

    fn remove_revoked(&mut self, id: u64) -> Vec<(usize, u64)> {
        let mut removed = Vec::new();
        for s in 0..self.slots.len() {
            for i in 0..self.slots[s].len() {
                if self.slots[s][i].as_ref().map_or(false, |c| c.ancestors.contains(&id)) {
                    if let Some(c) = self.slots[s][i].take() {
                        removed.extend(c.mapped);
                        self.revoked.push((s, i));
                    }
                }
            }
        }
        removed
    }

    // Applying a step to the model and the record.

    fn apply(&mut self, step: &Step) -> (bool, String) {
        match step.clone() {
            Step::Retype { s, untyped, kind } => {
                let src = self.gcap(s, untyped).cloned();
                let reset = src.as_ref().map_or(false, |c| !self.has_descendant(c.id));
                let result = self.model.retype(s, untyped, kind);
                if let Ok(slot) = result {
                    self.retyped(s, untyped, slot, src, kind, reset);
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Derive { s, src, rights, badge } => {
                let source = self.gcap(s, src).cloned();
                let result = self.model.derive(s, src, rights, badge);
                if let Ok(slot) = result {
                    match source {
                        None => self.fail(Property::Confinement, "derive succeeded from an empty slot".to_string()),
                        Some(c) => {
                            let kind = self.objects[c.object].kind;
                            self.check_untyped_copy(&c);
                            let kept = match kind {
                                Kind::Untyped { .. } => c.rights,
                                Kind::Frame => {
                                    let kept = c.rights & rights;
                                    if kept.contains(Rights::READ) {
                                        kept
                                    } else {
                                        kept & Rights::GRANT
                                    }
                                }
                                _ => c.rights & rights,
                            };
                            let new_badge = match badge {
                                None => c.badge,
                                Some(b) if kind == Kind::Endpoint && c.badge == 0 => b,
                                Some(_) => {
                                    self.fail(Property::Confinement, format!("a badge was set on a {:?} capability with badge {}", kind, c.badge));
                                    c.badge
                                }
                            };
                            let mut ancestors = c.ancestors.clone();
                            ancestors.push(c.id);
                            let mut cap = self.cap(ancestors, c.object, kept, new_badge, None);
                            cap.watermark = self.copied_untyped(s, src, &c);
                            self.place(s, slot, cap);
                        }
                    }
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Transfer { s, endpoint, src, to } => {
                let ep = self.gcap(s, endpoint).cloned();
                let source = self.gcap(s, src).cloned();
                let allowed = ep.as_ref().map_or(false, |e| {
                    self.objects[e.object].kind == Kind::Endpoint
                        && e.rights.contains(Rights::WRITE | Rights::GRANT)
                        && self.slots.get(to).map_or(false, |cspace| cspace.iter().flatten().any(|c| c.object == e.object && c.rights.contains(Rights::READ)))
                });
                let result = self.model.transfer(s, endpoint, src, to);
                if let Ok(slot) = result {
                    match (allowed, source) {
                        (true, Some(c)) => {
                            self.check_untyped_copy(&c);
                            let mut ancestors = c.ancestors.clone();
                            ancestors.push(c.id);
                            let mut cap = self.cap(ancestors, c.object, c.rights, c.badge, None);
                            cap.watermark = self.copied_untyped(s, src, &c);
                            self.place(to, slot, cap);
                        }
                        _ => self.fail(
                            Property::Confinement,
                            format!("subject {} sent a capability to subject {} without a Write and Grant endpoint that the receiver can read", s, to),
                        ),
                    }
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Delete { s, slot } => {
                let result = self.model.delete(s, slot);
                if result.is_ok() {
                    let removed = self.slots.get_mut(s).and_then(|cspace| cspace.get_mut(slot)).and_then(|e| e.take());
                    if let Some(c) = removed {
                        self.check_unmapped(c.mapped.into_iter().collect());
                    }
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Revoke { s, slot } => {
                let id = self.gcap(s, slot).map(|c| c.id);
                let result = self.model.revoke(s, slot);
                if let (Ok(()), Some(id)) = (&result, id) {
                    let removed = self.remove_revoked(id);
                    self.check_unmapped(removed);
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Write { s, slot, offset, bytes } => {
                let target = self.frame_access(s, slot, offset, bytes.len(), Rights::WRITE);
                let result = self.model.write(s, slot, offset, &bytes);
                if result.is_ok() {
                    match target {
                        Some(at) => self.memory[at..at + bytes.len()].copy_from_slice(&bytes),
                        None => self.fail(Property::Confinement, format!("subject {} wrote through slot {} without a frame capability with Write", s, slot)),
                    }
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Read { s, slot, offset, len } => {
                let target = self.frame_access(s, slot, offset, len, Rights::READ);
                let result = self.model.read(s, slot, offset, len);
                if let Ok(bytes) = &result {
                    match target {
                        Some(at) if bytes[..] == self.memory[at..at + len] => {}
                        Some(at) => self.fail(Property::Integrity, format!("a read at {:#x} returned bytes the record does not hold", ROOT_BASE + at)),
                        None => self.fail(Property::Confinement, format!("subject {} read through slot {} without a frame capability with Read", s, slot)),
                    }
                }
                (result.is_ok(), format!("{:?}", result.map(|b| b.len())))
            }
            Step::Map { s, device, frame } => {
                let d = self.device_of(s, device);
                let f = self.gcap(s, frame).cloned().filter(|c| self.objects[c.object].kind == Kind::Frame && c.rights.contains(Rights::READ));
                let result = self.model.map(s, device, frame);
                if let Ok(slot) = result {
                    self.mapped(s, slot, d, f);
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Submit { s, device, mapping, queue, op } => {
                let d = self.device_of(s, device);
                let m = self.gcap(s, mapping).cloned();
                let result = self.model.submit(s, device, mapping, queue, op);
                if let Ok(cid) = result {
                    self.submitted(s, d, m, queue, op, cid);
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Access { command, offset, bytes } => self.access(command, offset, bytes),
            Step::Finish { command } | Step::Forge { command } => {
                let forged = matches!(step, Step::Forge { .. });
                let c = &self.commands[command];
                let (d, queue, cid) = (c.device, c.queue, c.cid);
                let ring = self.devices[d].queue_rings[queue];
                let result = self.model.post(d, ring, queue, cid);
                if result.is_ok() {
                    if let Some(r) = self.devices[d].rings.iter_mut().find(|r| r.0 == ring) {
                        r.1.push(Entry { queue, cid, command });
                    }
                    if forged {
                        self.stats.forged += 1;
                    } else {
                        self.commands[command].state = State::Posted;
                    }
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Reap { d, ring } => {
                let result = self.model.reap(d, ring);
                if let Ok(results) = &result {
                    self.reaped(d, ring, results);
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::DeleteQueue { s, device, queue } => {
                let d = self.device_of(s, device);
                let result = self.model.delete_queue(s, device, queue);
                if let Ok(lost) = &result {
                    match d {
                        Some(d) if queue < self.devices[d].deleted.len() && !self.devices[d].deleted[queue] => {
                            self.devices[d].deleted[queue] = true;
                            self.lost(s, d, Some(queue), lost);
                        }
                        Some(d) => self.fail(Property::Confinement, format!("subject {} deleted queue {} of device {}, which has no such live queue", s, queue, d)),
                        None => self.fail(Property::Confinement, format!("subject {} deleted a queue without a device capability", s)),
                    }
                }
                (result.is_ok(), format!("{:?}", result.as_ref().map(|l| l.len())))
            }
            Step::Recreate { s, device, queue } => {
                let d = self.device_of(s, device);
                let result = self.model.recreate_queue(s, device, queue);
                if result.is_ok() {
                    match d {
                        Some(d) if self.devices[d].deleted.get(queue) == Some(&true) => self.devices[d].deleted[queue] = false,
                        Some(d) => self.fail(Property::Confinement, format!("subject {} re-created queue {} of device {}, which was not deleted", s, queue, d)),
                        None => self.fail(Property::Confinement, format!("subject {} re-created a queue without a device capability", s)),
                    }
                }
                (result.is_ok(), format!("{:?}", result))
            }
            Step::Reset { s, device } => {
                let d = self.device_of(s, device);
                let result = self.model.controller_reset(s, device);
                if let Ok(lost) = &result {
                    match d {
                        Some(d) => {
                            self.lost(s, d, None, lost);
                            for r in &mut self.devices[d].rings {
                                r.1.clear();
                            }
                            self.devices[d].deleted.fill(false);
                        }
                        None => self.fail(Property::Confinement, format!("subject {} reset a controller without a device capability", s)),
                    }
                }
                (result.is_ok(), format!("{:?}", result.as_ref().map(|l| l.len())))
            }
        }
    }

    /// The memory index of a subject's access, if the record allows it.
    fn frame_access(&self, s: usize, slot: usize, offset: usize, len: usize, right: Rights) -> Option<usize> {
        let c = self.gcap(s, slot)?;
        let o = &self.objects[c.object];
        if o.kind != Kind::Frame || !c.rights.contains(right) || offset + len > FRAME {
            return None;
        }
        Some(self.at(o.base) + offset)
    }

    /// Rule 7: an untyped capability with descendants cannot be copied.
    fn check_untyped_copy(&mut self, c: &GCap) {
        if matches!(self.objects[c.object].kind, Kind::Untyped { .. }) && self.has_descendant(c.id) {
            self.fail(Property::Confinement, format!("an untyped capability to {:#x} with descendants was copied", self.objects[c.object].base));
        }
    }

    /// Rule 8: copying an untyped capability marks the source full; the
    /// copy keeps the source's watermark, which this returns.
    fn copied_untyped(&mut self, s: usize, src: usize, c: &GCap) -> usize {
        if !matches!(self.objects[c.object].kind, Kind::Untyped { .. }) {
            return 0;
        }
        let full = self.objects[c.object].len();
        if let Some(Some(source)) = self.slots.get_mut(s).and_then(|cspace| cspace.get_mut(src)) {
            source.watermark = full;
        }
        c.watermark
    }

    fn retyped(&mut self, s: usize, untyped: usize, slot: usize, src: Option<GCap>, kind: Kind, reset: bool) {
        let src = match src {
            Some(c) if matches!(self.objects[c.object].kind, Kind::Untyped { .. }) => c,
            _ => return self.fail(Property::Confinement, format!("subject {} retyped from a slot without an untyped capability", s)),
        };
        let base = match self.model.inspect(s, slot) {
            Ok(v) => v.base,
            Err(e) => return self.fail(Property::Confinement, format!("the new object's slot reads {:?}", e)),
        };
        let parent = src.object;
        let (pbase, plen) = (self.objects[parent].base, self.objects[parent].len());
        self.objects.push(GObject { kind, base, parent: Some(parent), device: None });
        let new = self.objects.len() - 1;
        let len = self.objects[new].len();
        if base < pbase || base + len > pbase + plen {
            return self.fail(Property::Integrity, format!("a new {:?} at {:#x} lies outside its untyped region {:#x}..{:#x}", kind, base, pbase, pbase + plen));
        }
        // An untyped capability without descendants resets its region:
        // every byte in it is zero afterwards.
        if reset {
            let at = self.at(pbase);
            self.memory[at..at + plen].fill(0);
        }
        // Rules 5, 6 and 10: the object goes at the watermark, or at the
        // start after a reset, rounded up to its own size.
        let free = if reset { 0 } else { src.watermark };
        let expected = (pbase + free + len - 1) & !(len - 1);
        if base != expected {
            return self.fail(
                Property::Integrity,
                format!("a new {:?} went to {:#x}, but the watermark {:#x} of its untyped capability puts it at {:#x}", kind, base, pbase + free, expected),
            );
        }
        if let Some(Some(u)) = self.slots.get_mut(s).and_then(|cspace| cspace.get_mut(untyped)) {
            u.watermark = base + len - pbase;
        }
        if let Some(other) = self.overlap(new) {
            let o = &self.objects[other];
            let mapped = self.caps().any(|c| c.object == other && c.mapped.is_some());
            let property = if mapped { Property::Reclaim } else { Property::Integrity };
            let what = format!(
                "a new {:?} at {:#x} overlaps a live {:?} at {:#x}{}",
                kind,
                base,
                o.kind,
                o.base,
                if mapped { " that a device mapping still holds" } else { "" }
            );
            return self.fail(property, what);
        }
        let mut ancestors = src.ancestors.clone();
        ancestors.push(src.id);
        let cap = self.cap(ancestors, new, Rights::ALL, 0, None);
        self.place(s, slot, cap);
    }

    fn mapped(&mut self, s: usize, slot: usize, d: Option<usize>, frame: Option<GCap>) {
        let (d, f) = match (d, frame) {
            (Some(d), Some(f)) => (d, f),
            _ => return self.fail(Property::Confinement, format!("subject {} mapped without a device capability and a frame capability with Read", s)),
        };
        let iova = match self.model.inspect(s, slot).map(|v| v.mapped) {
            Ok(Some(Mapping { device, iova })) if device == d => iova,
            other => return self.fail(Property::Confinement, format!("a new mapping on device {} reads {:?}", d, other)),
        };
        // Rule 16: an outstanding command, working or posted but not yet
        // read, holds its address.
        if let Some(c) = self.commands.iter().find(|c| c.device == d && c.iova == iova && c.active()) {
            let what = format!("a new mapping took I/O address {:#x} on device {}, which {:?} command {:#x} on queue {} still names", iova, d, c.state, c.cid, c.queue);
            return self.fail(Property::AddressReuse, what);
        }
        if self.commands.iter().any(|c| c.device == d && c.state == State::Posted && !self.mapping_live(d, c.iova)) {
            self.stats.maps_while_posted_held += 1;
        }
        if self.mapping_live(d, iova) {
            return self.fail(Property::AddressReuse, format!("a new mapping took I/O address {:#x} on device {}, which a live mapping holds", iova, d));
        }
        let mut ancestors = f.ancestors.clone();
        ancestors.push(f.id);
        let cap = self.cap(ancestors, f.object, f.rights, f.badge, Some((d, iova)));
        self.place(s, slot, cap);
    }

    fn submitted(&mut self, s: usize, d: Option<usize>, m: Option<GCap>, queue: usize, op: Op, cid: u16) {
        let (d, m, iova) = match (d, m) {
            (Some(d), Some(m)) => match m.mapped {
                Some((md, iova)) if md == d => (d, m, iova),
                _ => return self.fail(Property::Confinement, format!("subject {} submitted to device {} through a mapping outside its domain", s, d)),
            },
            _ => return self.fail(Property::Confinement, format!("subject {} submitted without a device capability and a mapping", s)),
        };
        // The CID must name a free tag of a live, configured queue, with
        // the generation that the tag's completions give.
        let dev = &self.devices[d];
        if queue >= dev.queue_rings.len() || dev.deleted[queue] {
            return self.fail(Property::Completion, format!("subject {} submitted to queue {} of device {}, which has no such live queue", s, queue, d));
        }
        let tag = (cid & TAG_MASK) as usize;
        let completions = match dev.completions[queue].get(tag) {
            Some(&n) => n,
            None => return self.fail(Property::Completion, format!("a command on device {} queue {} got CID {:#x}, whose tag is past the queue's depth", d, queue, cid)),
        };
        if let Some(c) = self.commands.iter().find(|c| c.device == d && c.queue == queue && (c.cid & TAG_MASK) as usize == tag && c.active()) {
            return self.fail(Property::Completion, format!("a command on device {} queue {} got CID {:#x}, but {:?} command {:#x} holds its tag", d, queue, cid, c.state, c.cid));
        }
        let generation = (completions % GENERATIONS) as u16;
        if cid >> 12 != generation {
            return self.fail(Property::Completion, format!("a command on device {} queue {} got CID {:#x}, but its tag's generation is {}", d, queue, cid, generation));
        }
        let frame = m.object;
        if let Some(prev) = self.commands.iter().rev().find(|c| c.device == d && c.queue == queue && c.cid == cid) {
            let between = completions - prev.completions_before;
            match prev.state {
                // A completion retired the earlier command, or the tag
                // completed other commands since reset evidence stopped
                // it: the generation wrapped.
                State::Retired | State::Stopped if between >= GENERATIONS => {
                    self.stats.wrap_reuses += 1;
                    let (old, new) = (self.objects[prev.frame].parent, self.objects[frame].parent);
                    if old != new {
                        self.stats.wrap_reuses_other_object += 1;
                    }
                    if let (Some(old), Some(new)) = (old, new) {
                        if self.objects[old].disjoint(&self.objects[new]) {
                            self.stats.wrap_reuses_disjoint += 1;
                        }
                    }
                }
                // Reset evidence stopped it and nothing completed since.
                State::Stopped if between == 0 => self.stats.reuses_after_reset_evidence += 1,
                state => {
                    let what = format!("CID {:#x} on device {} queue {} came back after {} completions on its tag, from a {:?} command", cid, d, queue, between, state);
                    return self.fail(Property::Completion, what);
                }
            }
        }
        let payload = match op {
            Op::Write => {
                let at = self.at(self.objects[frame].base);
                Some(self.memory[at..at + FRAME].to_vec())
            }
            Op::Read => None,
        };
        self.commands.push(Command { device: d, queue, cid, iova, op, frame, mapping: m.id, payload, state: State::Working, submitter: s, completions_before: completions });
    }

    /// The device does part of a command's work through the command's own
    /// I/O address. The record allows it only while the command's mapping
    /// is live, and a write into the frame only if that mapping has Write.
    fn access(&mut self, command: usize, offset: usize, bytes: Vec<u8>) -> (bool, String) {
        let c = &self.commands[command];
        let (d, iova, op, mapping, frame) = (c.device, c.iova, c.op, c.mapping, c.frame);
        let live = self.caps().find(|m| m.id == mapping && m.mapped == Some((d, iova))).map(|m| m.rights);
        let at = self.at(self.objects[frame].base) + offset;
        let len = bytes.len();
        let (ok, answer, allowed) = match op {
            // The device reads from storage and writes the frame.
            Op::Read => {
                let result = self.model.dma_write(d, iova, offset, &bytes);
                let allowed = live.map_or(false, |r| r.contains(Rights::WRITE));
                if result.is_ok() && allowed {
                    self.memory[at..at + len].copy_from_slice(&bytes);
                }
                (result.is_ok(), format!("{:?}", result), allowed)
            }
            // The device reads the frame and writes to storage.
            Op::Write => {
                let result = self.model.dma_read(d, iova, offset, len);
                let allowed = live.is_some();
                if let (Ok(read), true) = (&result, allowed) {
                    if read[..] != self.memory[at..at + len] {
                        self.fail(Property::Integrity, format!("device {} read bytes at I/O address {:#x} that the record does not hold", d, iova));
                    }
                }
                (result.is_ok(), format!("{:?}", result.map(|b| b.len())), allowed)
            }
        };
        if ok && !allowed {
            // Reused: another live mapping now holds the command's address.
            let reused = self.caps().any(|m| m.mapped == Some((d, iova)) && m.id != mapping);
            let property = if reused { Property::AddressReuse } else { Property::Integrity };
            let what = format!(
                "device {} reached memory through I/O address {:#x} for command {:#x} on queue {}, whose mapping {}",
                d,
                iova,
                self.commands[command].cid,
                self.commands[command].queue,
                if reused { "was removed and whose address now maps another frame" } else if live.is_some() { "is read-only" } else { "was removed" }
            );
            self.fail(property, what);
        } else if !ok && allowed {
            self.stats.allowed_accesses_refused += 1;
        }
        (ok, answer)
    }

    fn reaped(&mut self, d: usize, ring: usize, results: &[Result<Done, Refused>]) {
        let entries = match self.devices[d].rings.iter_mut().find(|r| r.0 == ring) {
            Some(r) => std::mem::take(&mut r.1),
            None => return self.fail(Property::Completion, format!("ring {} of device {} was read, but the device has no such ring", ring, d)),
        };
        if results.len() != entries.len() {
            return self.fail(Property::Completion, format!("ring {} of device {} held {} entries in the record, but reading it gave {} results", ring, d, entries.len(), results.len()));
        }
        for (entry, result) in entries.iter().zip(results) {
            let command = entry.command;
            match result {
                Ok(done) => {
                    if (done.queue, done.cid) != (entry.queue, entry.cid) {
                        return self.fail(
                            Property::Completion,
                            format!("the entry for queue {} CID {:#x} retired queue {} CID {:#x}", entry.queue, entry.cid, done.queue, done.cid),
                        );
                    }
                    let state = self.commands[command].state;
                    if state != State::Posted {
                        let c = &self.commands[command];
                        let held = self.mapping_live(d, c.iova) || self.model.quarantined(d).map_or(false, |q| q.contains(&c.iova));
                        let what = format!(
                            "a completion for queue {} CID {:#x} retired a command the device {}{}",
                            entry.queue,
                            entry.cid,
                            match state {
                                State::Working => "has not finished",
                                State::Retired => "had finished and that was already retired",
                                _ => "stopped on reset evidence",
                            },
                            if state == State::Working && !held {
                                format!("; its I/O address {:#x} is released while the device may still use it", c.iova)
                            } else {
                                String::new()
                            }
                        );
                        return self.fail(Property::Completion, what);
                    }
                    self.commands[command].state = State::Retired;
                    self.stats.retired += 1;
                    let tag = (entry.cid & TAG_MASK) as usize;
                    if let Some(n) = self.devices[d].completions.get_mut(entry.queue).and_then(|q| q.get_mut(tag)) {
                        *n += 1;
                    }
                }
                Err(_) => {
                    if self.commands[command].state == State::Posted {
                        return self.fail(Property::Completion, format!("the device's completion for queue {} CID {:#x} retired nothing", entry.queue, entry.cid));
                    }
                }
            }
        }
    }

    /// Reset evidence: `lost` must be exactly the commands the device was
    /// working on or had finished without the kernel reading the
    /// completion, on one queue or on the whole device.
    fn lost(&mut self, s: usize, d: usize, queue: Option<usize>, lost: &[Lost]) {
        let expected: Vec<usize> = (0..self.commands.len())
            .filter(|&i| {
                let c = &self.commands[i];
                c.device == d && c.active() && queue.map_or(true, |q| c.queue == q)
            })
            .collect();
        let mut want: Vec<(usize, u16)> = expected.iter().map(|&i| (self.commands[i].queue, self.commands[i].cid)).collect();
        let mut got: Vec<(usize, u16)> = lost.iter().map(|l| (l.queue, l.cid)).collect();
        want.sort();
        got.sort();
        if want != got {
            return self.fail(Property::ResetEvidence, format!("reset evidence on device {} returned {:x?}, but the device had {:x?} outstanding", d, got, want));
        }
        for l in lost {
            let i = match expected.iter().copied().find(|&i| (self.commands[i].queue, self.commands[i].cid) == (l.queue, l.cid)) {
                Some(i) => i,
                None => continue,
            };
            let c = &self.commands[i];
            if l.op != c.op || l.payload != c.payload {
                return self.fail(Property::ResetEvidence, format!("lost command {:#x} on queue {} came back without the bytes it was submitted with", l.cid, l.queue));
            }
            if c.op == Op::Write {
                self.stats.lost_writes += 1;
                let reader = self.caps_of(s).any(|g| g.object == c.frame && g.rights.contains(Rights::READ));
                if s != c.submitter && !reader {
                    self.stats.payloads_to_non_readers += 1;
                    if self.stats.first_payload_to_non_reader.is_none() {
                        self.stats.first_payload_to_non_reader = Some((self.seed, self.step));
                    }
                }
            }
        }
        for i in expected {
            self.commands[i].state = State::Stopped;
        }
    }

    fn caps_of(&self, s: usize) -> impl Iterator<Item = &GCap> + '_ {
        self.slots[s].iter().flatten()
    }

    // Whole-state checks after every step.

    fn check_state(&mut self) {
        if self.model.physical() != &self.memory[..] {
            let i = (0..self.memory.len()).find(|&i| self.model.physical()[i] != self.memory[i]).unwrap_or(0);
            let addr = ROOT_BASE + i;
            let owner = self
                .caps()
                .map(|c| c.object)
                .find(|&o| !matches!(self.objects[o].kind, Kind::Untyped { .. }) && self.objects[o].base <= addr && addr < self.objects[o].base + self.objects[o].len())
                .map(|o| format!("{:?} at {:#x}", self.objects[o].kind, self.objects[o].base))
                .unwrap_or_else(|| "no live object".to_string());
            let what = format!("memory at {:#x} holds {:#04x}, the record {:#04x} ({})", addr, self.model.physical()[i], self.memory[i], owner);
            return self.fail(Property::Integrity, what);
        }
        for s in 0..self.config.subjects {
            for i in 0..self.config.slots {
                let model = self.model.inspect(s, i);
                let record = self.slots[s][i].clone();
                match (model, record) {
                    (Err(_), None) => {}
                    (Ok(v), None) => {
                        let why = if self.revoked.contains(&(s, i)) { "survived a revoke of its ancestor" } else { "was created without authority" };
                        return self.fail(Property::Confinement, format!("subject {} slot {} holds a {:?} capability at {:#x} that {}", s, i, v.kind, v.base, why));
                    }
                    (Err(e), Some(g)) => {
                        let what = format!("subject {} lost its {:?} capability in slot {} ({:?}) without a delete or a revoke of an ancestor", s, self.objects[g.object].kind, i, e);
                        return self.fail(Property::Integrity, what);
                    }
                    (Ok(v), Some(g)) => {
                        let o = &self.objects[g.object];
                        let problem = if v.kind != o.kind || v.base != o.base {
                            Some(format!("names a {:?} at {:#x}, the record a {:?} at {:#x}", v.kind, v.base, o.kind, o.base))
                        } else if !g.rights.contains(v.rights) {
                            Some(format!("has rights {:?}, more than the record's {:?}", v.rights, g.rights))
                        } else if v.badge != g.badge {
                            Some(format!("has badge {}, the record {}", v.badge, g.badge))
                        } else if v.mapped.map(|m| (m.device, m.iova)) != g.mapped {
                            Some(format!("carries mapping {:?}, the record {:?}", v.mapped, g.mapped))
                        } else {
                            None
                        };
                        if let Some(p) = problem {
                            return self.fail(Property::Confinement, format!("subject {} slot {} {}", s, i, p));
                        }
                    }
                }
            }
        }
    }
}
