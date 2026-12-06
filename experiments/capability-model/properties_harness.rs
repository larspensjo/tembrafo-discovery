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
use super::caps::{Kind, Op, Refused, Rights, Space, ROOT_BASE, ROOT_BITS, STALE};
use self::steps::{Choice, Step, WEIGHTS};

const FRAME: usize = 0x1000;
const TAG_MASK: u16 = 0xfff;
/// The CID's generation has four bits, so a key repeats after 16
/// completions on one tag.
const GENERATIONS: u64 = 16;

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

#[path = "properties_harness_runs.rs"]
mod runs;
#[path = "properties_harness_report.rs"]
mod report;
#[path = "properties_harness_steps.rs"]
mod steps;
#[path = "properties_harness_apply.rs"]
mod apply;
#[path = "properties_harness_device_record.rs"]
mod device_record;
pub use self::report::{build, Property, Violation};
pub use self::runs::{replay, run, scenario, Config, SCENARIOS};
