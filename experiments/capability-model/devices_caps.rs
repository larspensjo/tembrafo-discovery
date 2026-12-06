//! The capability model with devices (mod caps of devices.rs).
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ops::{BitAnd, BitOr};

/// The root untyped region: 64 KiB of physical memory at 1 MiB.
pub const ROOT_BASE: usize = 0x10_0000;
pub const ROOT_BITS: u32 = 16;
pub const FRAME_BITS: u32 = 12;
pub const ENDPOINT_BITS: u32 = 4;
pub const MIN_UNTYPED_BITS: u32 = 4;
/// What memory holds before the kernel first zeroes it.
pub const STALE: u8 = 0xa5;
/// Boot-time inbox endpoints live in kernel memory outside the root region.
const INBOX_BASE: usize = 0x1000;
/// Device registers also lie outside the root region.
const DEVICE_BASE: usize = 0xfe00_0000;
const FRAME: usize = 1 << FRAME_BITS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rights(u8);

impl Rights {
    pub const READ: Rights = Rights(1);
    pub const WRITE: Rights = Rights(2);
    pub const GRANT: Rights = Rights(4);
    pub const ALL: Rights = Rights(7);

    pub fn contains(self, other: Rights) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for Rights {
    type Output = Rights;
    fn bitor(self, other: Rights) -> Rights {
        Rights(self.0 | other.0)
    }
}

impl BitAnd for Rights {
    type Output = Rights;
    fn bitand(self, other: Rights) -> Rights {
        Rights(self.0 & other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Untyped { bits: u32 },
    Frame,
    Endpoint,
    /// A device with its own IOMMU domain, submission queues and
    /// completion rings. Devices exist from boot; retype cannot make one.
    Device,
}

impl Kind {
    fn bits(self) -> u32 {
        match self {
            Kind::Untyped { bits } => bits,
            Kind::Frame | Kind::Device => FRAME_BITS,
            Kind::Endpoint => ENDPOINT_BITS,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    NoSlot,
    EmptySlot,
    CSpaceFull,
    WrongType,
    NoRight,
    BadgeSet,
    RevokeFirst,
    NotEnoughMemory,
    InvalidSize,
    OutOfRange,
    NotReceiver,
    NotMapped,
    WrongDevice,
    UnknownDevice,
    UnknownQueue,
    UnknownRing,
    UnknownCommand,
    QueueFull,
    QueueDeleted,
    QueueLive,
    RingNotDrained,
    /// The IOMMU refused a device access.
    Fault,
}

/// A device mapping: the device, and the I/O address at which its IOMMU
/// domain maps one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub device: usize,
    pub iova: u64,
}

/// What a subject can learn about a capability in one of its slots.
#[derive(Debug, PartialEq, Eq)]
pub struct View {
    pub kind: Kind,
    pub base: usize,
    pub rights: Rights,
    pub badge: u64,
    pub mapped: Option<Mapping>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Object {
    id: u64,
    kind: Kind,
    base: usize,
}

/// A capability and its place in the derivation tree. `watermark` is
/// used only by untyped capabilities: the bytes of the region, counted
/// from its start, that allocation has passed. `mapped` is set only on
/// a mapping capability, which `map` makes from a frame capability.
#[derive(Clone, Debug)]
struct Cap {
    id: u64,
    parent: Option<u64>,
    object: Object,
    rights: Rights,
    badge: u64,
    watermark: usize,
    mapped: Option<Mapping>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// The device reads from storage and writes the frame.
    Read,
    /// The device reads the frame and writes to storage.
    Write,
}

/// A command retired by a completion that the kernel read from a ring.
#[derive(Debug, PartialEq)]
pub struct Done {
    pub queue: usize,
    pub cid: u16,
}

/// A command retired by reset evidence instead of a completion. A write
/// keeps the bytes it was submitted with, so that a retry-safe write can
/// be replayed after its frame is gone.
#[derive(Debug, PartialEq)]
pub struct Lost {
    pub queue: usize,
    pub cid: u16,
    pub op: Op,
    pub payload: Option<Vec<u8>>,
}

/// What happened to device mappings and untyped regions, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A device's translation was removed and invalidated.
    Unmapped { device: usize, iova: u64 },
    /// An untyped region was reset: `len` bytes from `base` were zeroed.
    Reset { base: usize, len: usize },
}

thread_local! {
    static TRACE: RefCell<Vec<Event>> = RefCell::new(Vec::new());
}

fn note(event: Event) {
    let _ = TRACE.try_with(|trace| trace.borrow_mut().push(event));
}

/// The events recorded on this thread since the last call.
pub fn take_trace() -> Vec<Event> {
    TRACE.with(|trace| std::mem::take(&mut *trace.borrow_mut()))
}

/// Bound at submission: the key that names it, its I/O address and, for
/// a write, a copy of the frame's bytes.
struct Command {
    queue: usize,
    cid: u16,
    iova: u64,
    op: Op,
    payload: Option<Vec<u8>>,
}

/// A submission queue. Per tag: a 4-bit counter placed in the CID's top
/// bits, as Linux's NVMe driver does, and the outstanding command, if
/// any. `deleted` holds its ring's epoch when Delete I/O Submission
/// Queue finished.
struct Queue {
    ring: usize,
    deleted: Option<u32>,
    tags: Vec<(u16, Option<Command>)>,
}

/// A completion ring that several submission queues may share. The
/// device appends entries and only the kernel reads them.
struct Ring {
    name: usize,
    epoch: u32,
    entries: VecDeque<(usize, u16)>,
}

const TAG_BITS: u16 = 12;
const TAG_MASK: u16 = (1 << TAG_BITS) - 1;

/// What a deleted queue records, and waits to see change: the epoch of
/// its own ring (rule 18).
/// Mutant break_epoch_any: the sum of every ring's epoch, so that
/// draining any of the device's rings lets the queue return.
fn drain_mark(rings: &[Ring], ring: usize) -> u32 {
    if cfg!(break_epoch_any) {
        rings.iter().map(|r| r.epoch).sum()
    } else {
        rings[ring].epoch
    }
}

/// A device: its IOMMU domain, as (I/O address, frame base, rights)
/// entries, its I/O address allocator, its queues and its rings.
struct Device {
    object: u64,
    iommu: Vec<(u64, usize, Rights)>,
    free_iovas: Vec<u64>,
    next_iova: u64,
    queues: Vec<Queue>,
    rings: Vec<Ring>,
}

impl Device {
    /// `queue_rings[q]` names the completion ring of submission queue
    /// `q`. A ring number is a name: the device holds one ring per
    /// distinct name.
    fn new(object: u64, queue_rings: &[usize], depth: usize) -> Device {
        assert!(depth <= TAG_MASK as usize + 1);
        let mut rings: Vec<Ring> = Vec::new();
        let mut queues = Vec::new();
        for &name in queue_rings {
            let ring = match rings.iter().position(|r| r.name == name) {
                Some(ring) => ring,
                None => {
                    rings.push(Ring { name, epoch: 0, entries: VecDeque::new() });
                    rings.len() - 1
                }
            };
            queues.push(Queue { ring, deleted: None, tags: (0..depth).map(|_| (0, None)).collect() });
        }
        Device { object, iommu: Vec::new(), free_iovas: Vec::new(), next_iova: 0, queues, rings }
    }

    fn ring(&self, name: usize) -> Result<usize, Refused> {
        self.rings.iter().position(|r| r.name == name).ok_or(Refused::UnknownRing)
    }

    fn commands(&self) -> impl Iterator<Item = &Command> + '_ {
        self.queues.iter().flat_map(|q| q.tags.iter()).filter_map(|t| t.1.as_ref())
    }

    /// A fresh I/O address, or the most recently released one.
    fn allocate(&mut self) -> u64 {
        match self.free_iovas.pop() {
            Some(iova) => iova,
            None => {
                self.next_iova += FRAME as u64;
                self.next_iova
            }
        }
    }

    /// An I/O page table holds one entry per address.
    fn install(&mut self, iova: u64, base: usize, rights: Rights) {
        self.iommu.retain(|e| e.0 != iova);
        self.iommu.push((iova, base, rights));
    }

    /// Stands for clearing the entry, INVALIDATE_IOMMU_PAGES and a
    /// finished COMPLETION_WAIT, with ATS disabled for the device (AMD
    /// IOMMU rev. 3.05, §2.4.1).
    fn invalidate(&mut self, iova: u64) {
        self.iommu.retain(|e| e.0 != iova);
    }
}

/// The kernel's state. An object exists while any capability names it,
/// so deleting the last capability to an object destroys it. Its bytes
/// stay in memory until its untyped region is reset.
///
/// Every operation takes the acting subject's number from its caller
/// and trusts it. The private fields stop a caller from building or
/// altering a capability, but not from acting as another subject: the
/// harness that calls the model chooses the actor, as seL4 knows which
/// thread made a system call. Device-side calls (`post`, `dma_read`,
/// `dma_write`) and the kernel's `reap` take a device number instead.
pub struct Space {
    memory: Vec<u8>,
    cspaces: Vec<Vec<Option<Cap>>>,
    next_id: u64,
    devices: Vec<Device>,
}

fn align_up(address: usize, bits: u32) -> usize {
    let mask = (1usize << bits) - 1;
    (address + mask) & !mask
}

impl Space {
    /// Subject 0 receives the root untyped capability in slot 0 and, in
    /// slot k, a capability with all rights to subject k's inbox
    /// endpoint. Subject k receives a read-only copy of that capability
    /// in its own slot 0. The root capability starts full, so its first
    /// retype resets the region and zeroes the stale bytes, as seL4's
    /// boot code hands out untyped capabilities (boot.c, line 716).
    pub fn boot(subjects: usize, slots: usize) -> Space {
        assert!(subjects >= 1 && slots > subjects);
        let mut space = Space { memory: vec![STALE; 1 << ROOT_BITS], cspaces: vec![vec![None; slots]; subjects], next_id: 0, devices: Vec::new() };
        let root = space.object(Kind::Untyped { bits: ROOT_BITS }, ROOT_BASE);
        let id = space.id();
        space.cspaces[0][0] = Some(Cap { id, parent: None, object: root, rights: Rights::ALL, badge: 0, watermark: 1 << ROOT_BITS, mapped: None });
        for k in 1..subjects {
            let inbox = space.object(Kind::Endpoint, INBOX_BASE + (k << ENDPOINT_BITS));
            let send = space.id();
            space.cspaces[0][k] = Some(Cap { id: send, parent: None, object: inbox, rights: Rights::ALL, badge: 0, watermark: 0, mapped: None });
            let id = space.id();
            space.cspaces[k][0] = Some(Cap { id, parent: Some(send), object: inbox, rights: Rights::READ, badge: 0, watermark: 0, mapped: None });
        }
        space
    }

    /// As `boot`, and subject 0 also receives a capability to device n
    /// in slot `subjects + n`. `devices[n]` gives device n's queue-to-ring
    /// names and queue depth.
    pub fn boot_with_devices(subjects: usize, slots: usize, devices: &[(&[usize], usize)]) -> Space {
        assert!(slots > subjects + devices.len());
        let mut space = Space::boot(subjects, slots);
        for (n, &(queue_rings, depth)) in devices.iter().enumerate() {
            let object = space.object(Kind::Device, DEVICE_BASE + (n << FRAME_BITS));
            let id = space.id();
            space.cspaces[0][subjects + n] = Some(Cap { id, parent: None, object, rights: Rights::ALL, badge: 0, watermark: 0, mapped: None });
            space.devices.push(Device::new(object.id, queue_rings, depth));
        }
        space
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn object(&mut self, kind: Kind, base: usize) -> Object {
        Object { id: self.id(), kind, base }
    }

    fn cap(&self, s: usize, slot: usize) -> Result<&Cap, Refused> {
        match self.cspaces.get(s).and_then(|cspace| cspace.get(slot)) {
            None => Err(Refused::NoSlot),
            Some(None) => Err(Refused::EmptySlot),
            Some(Some(cap)) => Ok(cap),
        }
    }

    fn cap_mut(&mut self, s: usize, slot: usize) -> Result<&mut Cap, Refused> {
        match self.cspaces.get_mut(s).and_then(|cspace| cspace.get_mut(slot)) {
            None => Err(Refused::NoSlot),
            Some(None) => Err(Refused::EmptySlot),
            Some(Some(cap)) => Ok(cap),
        }
    }

    fn free_slot(&self, s: usize) -> Result<usize, Refused> {
        let cspace = self.cspaces.get(s).ok_or(Refused::NoSlot)?;
        cspace.iter().position(|slot| slot.is_none()).ok_or(Refused::CSpaceFull)
    }

    fn caps(&self) -> impl Iterator<Item = &Cap> + '_ {
        self.cspaces.iter().flatten().flatten()
    }

    fn has_children(&self, id: u64) -> bool {
        self.caps().any(|cap| cap.parent == Some(id))
    }

    pub fn inspect(&self, s: usize, slot: usize) -> Result<View, Refused> {
        let cap = self.cap(s, slot)?;
        Ok(View { kind: cap.object.kind, base: cap.object.base, rights: cap.rights, badge: cap.badge, mapped: cap.mapped })
    }

    /// Create one object from untyped memory and put a capability to it,
    /// with all rights, in the subject's first free slot. While the
    /// untyped capability has children, the object goes past the
    /// watermark, aligned to its size. Without children, the region is
    /// reset first: the watermark returns to the start and every byte
    /// below it is zeroed (untyped.c, lines 182-225 and 234-271).
    pub fn retype(&mut self, s: usize, untyped: usize, kind: Kind) -> Result<usize, Refused> {
        let cap = self.cap(s, untyped)?.clone();
        let region_bits = match cap.object.kind {
            Kind::Untyped { bits } => bits,
            _ => return Err(Refused::WrongType),
        };
        match kind {
            Kind::Untyped { bits } if bits < MIN_UNTYPED_BITS => return Err(Refused::InvalidSize),
            Kind::Device => return Err(Refused::WrongType),
            _ => {}
        }
        let bits = kind.bits();
        let reset = !self.has_children(cap.id);
        #[cfg(not(break_watermark))]
        let free = if reset { 0 } else { cap.watermark };
        // Mutant break_watermark (item 2's rule 5, re-added for item 5):
        // reuse the lowest freed space, unzeroed.
        #[cfg(break_watermark)]
        let free = if reset { 0 } else { self.lowest_gap(&cap, bits) };
        if bits > region_bits || (1usize << region_bits) - free < 1 << bits {
            return Err(Refused::NotEnoughMemory);
        }
        let slot = self.free_slot(s)?;
        if reset {
            // Mutant break_reset_zero (item 2's rule 6, re-added for
            // item 5): reset without zeroing.
            if !cfg!(break_reset_zero) {
                let at = cap.object.base - ROOT_BASE;
                self.memory[at..at + cap.watermark].fill(0);
            }
            note(Event::Reset { base: cap.object.base, len: cap.watermark });
        }
        // Mutant break_align (item 2's rule 10, re-added for the review
        // of items 4 to 6): allocate at the watermark, unaligned.
        let start = if cfg!(break_align) { cap.object.base + free } else { align_up(cap.object.base + free, bits) };
        let watermark = start + (1 << bits) - cap.object.base;
        #[cfg(break_watermark)]
        let watermark = if reset { watermark } else { watermark.max(cap.watermark) };
        self.cap_mut(s, untyped)?.watermark = watermark;
        let object = self.object(kind, start);
        let id = self.id();
        self.cspaces[s][slot] = Some(Cap { id, parent: Some(cap.id), object, rights: Rights::ALL, badge: 0, watermark: 0, mapped: None });
        Ok(slot)
    }

    /// For mutant break_watermark: the lowest offset in the region, at
    /// the object's alignment, that no live object inside it overlaps.
    #[cfg(break_watermark)]
    fn lowest_gap(&self, untyped: &Cap, bits: u32) -> usize {
        let (base, size) = (untyped.object.base, 1usize << untyped.object.kind.bits());
        if bits > untyped.object.kind.bits() {
            return size;
        }
        let live: Vec<(usize, usize)> = self
            .caps()
            .map(|c| (c.object.base, c.object.base + (1usize << c.object.kind.bits())))
            .filter(|&(lo, hi)| !(lo <= base && base + size <= hi))
            .collect();
        (0..size >> bits)
            .map(|i| i << bits)
            .find(|&off| live.iter().all(|&(lo, hi)| hi <= base + off || base + off + (1 << bits) <= lo))
            .unwrap_or(size)
    }

    /// Copy (no badge) or mint (a badge) a capability into the subject's
    /// first free slot, as a child of the source.
    pub fn derive(&mut self, s: usize, src: usize, rights: Rights, badge: Option<u64>) -> Result<usize, Refused> {
        self.cap(s, src)?;
        let slot = self.free_slot(s)?;
        let cap = self.derived(s, src, rights, badge)?;
        self.cspaces[s][slot] = Some(cap);
        Ok(slot)
    }

    /// The capability that a copy, mint or transfer of `src` produces,
    /// as a child of `src` (cnode.c, lines 121-183).
    fn derived(&mut self, s: usize, src: usize, rights: Rights, badge: Option<u64>) -> Result<Cap, Refused> {
        let source = self.cap(s, src)?.clone();
        let mut cap = Cap { parent: Some(source.id), ..source.clone() };
        match source.object.kind {
            // An untyped capability has no rights to mask, and one with
            // children cannot be copied (objecttype.c, deriveCap).
            // Mutants break_revoke_first, copy it anyway, and
            // break_copy_watermark, the copy starts at the region's start
            // (item 2's rules 7 and 8, re-added for the review of items 4
            // to 6).
            Kind::Untyped { .. } => {
                if self.has_children(source.id) && !cfg!(break_revoke_first) {
                    return Err(Refused::RevokeFirst);
                }
                if cfg!(break_copy_watermark) {
                    cap.watermark = 0;
                }
            }
            // Requested rights above the source's are silently dropped
            // (objecttype.c, maskCapRights). An x86 frame has no
            // write-only form: without Read, a frame capability is
            // kernel-only and can neither read nor write (x86 vspace.c,
            // maskVMRights).
            _ => {
                // Mutant break_rights (item 2's rule 1, re-added for item
                // 5): keep the requested rights.
                let mut kept = if cfg!(break_rights) { rights } else { source.rights & rights };
                if source.object.kind == Kind::Frame && !kept.contains(Rights::READ) {
                    kept = Rights(kept.0 & !Rights::WRITE.0);
                }
                cap.rights = kept;
            }
        }
        if let Some(badge) = badge {
            if source.object.kind != Kind::Endpoint {
                return Err(Refused::WrongType);
            }
            // A badge cannot change once set (objecttype.c, updateCapData).
            if source.badge != 0 {
                return Err(Refused::BadgeSet);
            }
            cap.badge = badge;
        }
        // The source of an untyped copy is marked full, so that it cannot
        // allocate in the region that the copy now allocates from
        // (cnode.c, setUntypedCapAsFull). The copy keeps the watermark.
        // Mutant break_untyped_full (item 2's rule 8, re-added for the
        // review of items 4 to 6): leave the source's watermark alone.
        if let Kind::Untyped { bits } = source.object.kind {
            if !cfg!(break_untyped_full) {
                self.cap_mut(s, src)?.watermark = 1 << bits;
            }
        }
        // Rule 12: a copy of a mapping capability is an unmapped frame
        // capability (x86-64 objecttype.c, Mode_deriveCap).
        // Mutant break_copy_mapping: the copy claims the mapping too.
        if !cfg!(break_copy_mapping) {
            cap.mapped = None;
        }
        cap.id = self.id();
        Ok(cap)
    }

    /// Send a capability derived from `src` to subject `to`, into its
    /// first free slot. It keeps the rights it has in `src`, as seL4
    /// derives a sent capability without a mask (thread.c,
    /// transferCaps). To send fewer rights, the sender derives a
    /// restricted copy first and sends that. The sender's endpoint
    /// capability needs Write and Grant (seL4 manual 17.0.0, §4.2.2),
    /// and `to` must hold a Read capability to the same endpoint, so
    /// that it could be the one waiting there.
    pub fn transfer(&mut self, s: usize, endpoint: usize, src: usize, to: usize) -> Result<usize, Refused> {
        let ep = self.cap(s, endpoint)?;
        if ep.object.kind != Kind::Endpoint {
            return Err(Refused::WrongType);
        }
        if !ep.rights.contains(Rights::WRITE | Rights::GRANT) {
            return Err(Refused::NoRight);
        }
        let endpoint = ep.object.id;
        let cspace = self.cspaces.get(to).ok_or(Refused::NoSlot)?;
        // Mutant break_receiver (item 2's rule 9, re-added for item 5):
        // deliver to anyone.
        if !cspace.iter().flatten().any(|cap| cap.object.id == endpoint && cap.rights.contains(Rights::READ)) && !cfg!(break_receiver) {
            return Err(Refused::NotReceiver);
        }
        self.cap(s, src)?;
        let slot = self.free_slot(to)?;
        let cap = self.derived(s, src, Rights::ALL, None)?;
        self.cspaces[to][slot] = Some(cap);
        Ok(slot)
    }

    /// Delete one capability. Its children stay in the derivation tree
    /// under its parent, as seL4 unlinks only the deleted entry from its
    /// derivation list (cnode.c, emptySlot). Deleting a mapping
    /// capability removes its mapping.
    pub fn delete(&mut self, s: usize, slot: usize) -> Result<(), Refused> {
        let cap = self.cap(s, slot)?.clone();
        self.cspaces[s][slot] = None;
        for child in self.cspaces.iter_mut().flatten().flatten() {
            if child.parent == Some(cap.id) {
                // Mutant break_reparent (item 2's rule 4, re-added for
                // item 5): the children leave the tree.
                child.parent = if cfg!(break_reparent) { None } else { cap.parent };
            }
        }
        self.remove_mapping(&cap);
        Ok(())
    }

    /// Delete every capability derived from the one in `slot`, at any
    /// depth and in any subject's slots, but not that capability itself
    /// (cnode.c, cteRevoke). Each deleted mapping capability removes
    /// its mapping.
    pub fn revoke(&mut self, s: usize, slot: usize) -> Result<(), Refused> {
        let id = self.cap(s, slot)?.id;
        // Mutant break_revoke (item 2's rule 3, re-added for item 5):
        // delete only the direct children, whose own children then move
        // up under the revoked capability.
        if cfg!(break_revoke) {
            let mut children = Vec::new();
            for (holder, cspace) in self.cspaces.iter().enumerate() {
                for (at, cap) in cspace.iter().enumerate() {
                    if cap.as_ref().map_or(false, |cap| cap.parent == Some(id)) {
                        children.push((holder, at));
                    }
                }
            }
            for (holder, at) in children {
                self.delete(holder, at)?;
            }
            return Ok(());
        }
        let mut doomed = vec![id];
        loop {
            let more: Vec<u64> = self
                .caps()
                .filter(|cap| !doomed.contains(&cap.id) && cap.parent.map_or(false, |p| doomed.contains(&p)))
                .map(|cap| cap.id)
                .collect();
            if more.is_empty() {
                break;
            }
            doomed.extend(more);
        }
        let mut removed = Vec::new();
        for entry in self.cspaces.iter_mut().flatten() {
            if entry.as_ref().map_or(false, |cap| cap.id != id && doomed.contains(&cap.id)) {
                removed.extend(entry.take());
            }
        }
        for cap in &removed {
            self.remove_mapping(cap);
        }
        Ok(())
    }

    /// The memory index of `len` bytes at `offset` in a frame, if the
    /// capability is a frame capability with `right` and the bytes lie
    /// inside the frame.
    fn frame(&self, s: usize, slot: usize, offset: usize, len: usize, right: Rights) -> Result<usize, Refused> {
        let cap = self.cap(s, slot)?;
        if cap.object.kind != Kind::Frame {
            return Err(Refused::WrongType);
        }
        if !cap.rights.contains(right) {
            return Err(Refused::NoRight);
        }
        match offset.checked_add(len) {
            Some(end) if end <= FRAME => Ok(cap.object.base - ROOT_BASE + offset),
            _ => Err(Refused::OutOfRange),
        }
    }

    pub fn read(&self, s: usize, slot: usize, offset: usize, len: usize) -> Result<Vec<u8>, Refused> {
        let at = self.frame(s, slot, offset, len, Rights::READ)?;
        Ok(self.memory[at..at + len].to_vec())
    }

    pub fn write(&mut self, s: usize, slot: usize, offset: usize, bytes: &[u8]) -> Result<(), Refused> {
        let at = self.frame(s, slot, offset, bytes.len(), Rights::WRITE)?;
        self.memory[at..at + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    // Devices.

    fn device(&self, d: usize) -> Result<&Device, Refused> {
        self.devices.get(d).ok_or(Refused::UnknownDevice)
    }

    /// The number of the device that a device capability names.
    fn device_of(&self, s: usize, slot: usize) -> Result<usize, Refused> {
        let cap = self.cap(s, slot)?;
        if cap.object.kind != Kind::Device {
            return Err(Refused::WrongType);
        }
        let object = cap.object.id;
        self.devices.iter().position(|d| d.object == object).ok_or(Refused::WrongType)
    }

    /// Map the frame that a frame capability names into a device's
    /// IOMMU domain, at a fresh or released I/O address. The mapping is
    /// a new capability in the subject's first free slot: a child of
    /// the frame capability, with its rights.
    pub fn map(&mut self, s: usize, device: usize, frame: usize) -> Result<usize, Refused> {
        let d = self.device_of(s, device)?;
        let cap = self.cap(s, frame)?.clone();
        if cap.object.kind != Kind::Frame {
            return Err(Refused::WrongType);
        }
        // Rule 14: the device may read the frame only if the capability
        // has Read, and write it only if it has Write too. A kernel-only
        // capability cannot be mapped (x86 iospace.c, lines 382-391).
        if !cap.rights.contains(Rights::READ) {
            return Err(Refused::NoRight);
        }
        let slot = self.free_slot(s)?;
        let iova = self.devices[d].allocate();
        // Mutant break_map_rights: the device may always write.
        let rights = if cfg!(break_map_rights) { Rights::READ | Rights::WRITE } else { cap.rights & (Rights::READ | Rights::WRITE) };
        self.devices[d].install(iova, cap.object.base, rights);
        // Rule 12: the mapping is a child of the frame capability, so it
        // holds the frame and revoking an ancestor removes it.
        // Mutant break_map_child: the mapping has no parent.
        // Mutant break_map_parent: the mapping goes beside the frame
        // capability, under that capability's own parent.
        let parent = if cfg!(break_map_child) {
            None
        } else if cfg!(break_map_parent) {
            cap.parent
        } else {
            Some(cap.id)
        };
        let id = self.id();
        self.cspaces[s][slot] = Some(Cap { id, parent, mapped: Some(Mapping { device: d, iova }), ..cap });
        Ok(slot)
    }

    /// Called when a capability has left its slot, by delete or revoke.
    /// If it was a mapping capability, the device loses the mapping.
    fn remove_mapping(&mut self, cap: &Cap) {
        if let Some(m) = cap.mapped {
            // Rule 13: remove and invalidate the device's translation
            // (x86 iospace.c, unmapIOPage; AMD IOMMU rev. 3.05, §2.4.1).
            // Mutant break_invalidate: leave the translation in place.
            if !cfg!(break_invalidate) {
                self.devices[m.device].invalidate(m.iova);
                note(Event::Unmapped { device: m.device, iova: m.iova });
            }
            self.release_if_unused(m.device, m.iova);
        }
    }

    fn is_mapped(&self, d: usize, iova: u64) -> bool {
        self.caps().any(|cap| cap.mapped == Some(Mapping { device: d, iova }))
    }

    /// Return an I/O address to the allocator once nothing holds it.
    fn release_if_unused(&mut self, d: usize, iova: u64) {
        // Rule 16: an outstanding command holds its I/O address after
        // its mapping is gone, until the command retires.
        // Mutant break_quarantine: only mappings hold an address.
        let named = !cfg!(break_quarantine) && self.devices[d].commands().any(|c| c.iova == iova);
        let mapped = self.is_mapped(d, iova);
        let device = &mut self.devices[d];
        if !named && !mapped && !device.free_iovas.contains(&iova) {
            device.free_iovas.push(iova);
        }
    }

    /// Submit a command through a mapping capability. The command binds
    /// the mapping's I/O address and, for a write, a copy of the
    /// frame's bytes. Legal while other commands name the same frame.
    pub fn submit(&mut self, s: usize, device: usize, mapping: usize, queue: usize, op: Op) -> Result<u16, Refused> {
        let d = self.device_of(s, device)?;
        let cap = self.cap(s, mapping)?;
        let m = cap.mapped.ok_or(Refused::NotMapped)?;
        let at = cap.object.base - ROOT_BASE;
        // Rule 15: the mapping must be in this device's domain.
        // Mutant break_wrong_device: accept another device's mapping.
        if m.device != d && !cfg!(break_wrong_device) {
            return Err(Refused::WrongDevice);
        }
        // Rule 19: a write keeps a copy of the whole frame as it is at
        // submission. Mutant break_payload: it keeps none.
        // Mutant break_payload_prefix: it keeps the first 16 bytes.
        let kept = if cfg!(break_payload_prefix) { 16 } else { FRAME };
        let payload = match op {
            Op::Write if !cfg!(break_payload) => Some(self.memory[at..at + kept].to_vec()),
            _ => None,
        };
        let q = self.devices[d].queues.get_mut(queue).ok_or(Refused::UnknownQueue)?;
        if q.deleted.is_some() {
            return Err(Refused::QueueDeleted);
        }
        let tag = q.tags.iter().position(|t| t.1.is_none()).ok_or(Refused::QueueFull)?;
        let cid = q.tags[tag].0 << TAG_BITS | tag as u16;
        q.tags[tag].1 = Some(Command { queue, cid, iova: m.iova, op, payload });
        Ok(cid)
    }

    /// The device writes a completion entry into one of its rings.
    /// Nothing is checked here, because whoever can write the ring
    /// chooses its contents.
    pub fn post(&mut self, d: usize, ring: usize, queue: usize, cid: u16) -> Result<(), Refused> {
        let device = self.devices.get_mut(d).ok_or(Refused::UnknownDevice)?;
        let ring = device.ring(ring)?;
        device.rings[ring].entries.push_back((queue, cid));
        // Mutant break_quarantine_posted (rule 16, added for the review
        // of items 4 to 6): an unmapped address is released when a
        // completion is posted, before the kernel has read it.
        if cfg!(break_quarantine_posted) {
            let iova = device.queues.get(queue).and_then(|q| q.tags.get((cid & TAG_MASK) as usize)).and_then(|t| t.1.as_ref()).map(|c| c.iova);
            if let Some(iova) = iova {
                if !self.is_mapped(d, iova) && !self.devices[d].free_iovas.contains(&iova) {
                    self.devices[d].free_iovas.push(iova);
                }
            }
        }
        Ok(())
    }

    /// The kernel reads every entry in a ring, in order, and retires at
    /// most one command per entry. The ring is then drained and its
    /// epoch advances.
    pub fn reap(&mut self, d: usize, ring: usize) -> Result<Vec<Result<Done, Refused>>, Refused> {
        let device = self.devices.get_mut(d).ok_or(Refused::UnknownDevice)?;
        let ring = device.ring(ring)?;
        let entries: Vec<(usize, u16)> = device.rings[ring].entries.drain(..).collect();
        let results = entries.into_iter().map(|(queue, cid)| self.retire(d, ring, queue, cid)).collect();
        self.devices[d].rings[ring].epoch += 1;
        Ok(results)
    }

    /// Consume at most one outstanding command, found by the key that
    /// an entry on the ring at position `ring` reports.
    fn retire(&mut self, d: usize, ring: usize, queue: usize, cid: u16) -> Result<Done, Refused> {
        // Rule 17: the entry must name a queue that completes on this
        // ring. Mutant break_wrong_ring: accept any queue.
        let q = match self.devices[d].queues.get_mut(queue) {
            Some(q) if q.ring == ring || cfg!(break_wrong_ring) => q,
            _ => return Err(Refused::UnknownQueue),
        };
        if q.deleted.is_some() {
            return Err(Refused::QueueDeleted);
        }
        let entry = q.tags.get_mut((cid & TAG_MASK) as usize).ok_or(Refused::UnknownCommand)?;
        // Rule 17: the generation bits must match the tag's counter.
        // Mutant break_generation: ignore them.
        if entry.0 != cid >> TAG_BITS && !cfg!(break_generation) {
            return Err(Refused::UnknownCommand);
        }
        let command = entry.1.take().ok_or(Refused::UnknownCommand)?;
        entry.0 = (entry.0 + 1) & 0xf;
        // Mutant break_reap_extra (rule 17, added for the review of items
        // 4 to 6): the completion also silently discards the queue's next
        // outstanding command, and that command's address is released.
        if cfg!(break_reap_extra) {
            if let Some(extra) = q.tags.iter_mut().find_map(|t| t.1.take()) {
                self.release_if_unused(d, extra.iova);
            }
        }
        // Mutant break_quarantine_last: a retiring command releases its
        // unmapped address even while another command still names it.
        if cfg!(break_quarantine_last) && !self.is_mapped(d, command.iova) {
            let device = &mut self.devices[d];
            if !device.free_iovas.contains(&command.iova) {
                device.free_iovas.push(command.iova);
            }
        } else {
            self.release_if_unused(d, command.iova);
        }
        Ok(Done { queue: command.queue, cid: command.cid })
    }

    /// Trusted evidence that Delete I/O Submission Queue finished (NVMe
    /// 2.3, §5.3.4). The queue's commands retire and release their I/O
    /// addresses.
    pub fn delete_queue(&mut self, s: usize, device: usize, queue: usize) -> Result<Vec<Lost>, Refused> {
        let d = self.device_of(s, device)?;
        let dev = &mut self.devices[d];
        let q = dev.queues.get_mut(queue).ok_or(Refused::UnknownQueue)?;
        if q.deleted.is_some() {
            return Err(Refused::QueueDeleted);
        }
        q.deleted = Some(drain_mark(&dev.rings, q.ring));
        let commands: Vec<Command> = q.tags.iter_mut().filter_map(|t| t.1.take()).collect();
        Ok(self.retire_all(d, commands))
    }

    /// Re-create a deleted queue on its ring, once no completion it
    /// posted before deletion can still be read there. A queue that was
    /// never deleted is refused, and its outstanding commands stay.
    pub fn recreate_queue(&mut self, s: usize, device: usize, queue: usize) -> Result<(), Refused> {
        let d = self.device_of(s, device)?;
        let dev = &mut self.devices[d];
        let q = dev.queues.get_mut(queue).ok_or(Refused::UnknownQueue)?;
        match q.deleted {
            None => Err(Refused::QueueLive),
            // Rule 18: the ring must have been drained or replaced
            // since the deletion. Mutant break_epoch: skip the check.
            Some(mark) if drain_mark(&dev.rings, q.ring) == mark && !cfg!(break_epoch) => Err(Refused::RingNotDrained),
            Some(_) => {
                q.deleted = None;
                Ok(())
            }
        }
    }

    /// Trusted evidence of a controller reset: CSTS.RDY = 0 after
    /// CC.EN = 0 (NVMe 2.3, §3.7.2). Every command retires, every ring
    /// starts a new epoch, and the queues are re-created.
    pub fn controller_reset(&mut self, s: usize, device: usize) -> Result<Vec<Lost>, Refused> {
        let d = self.device_of(s, device)?;
        let dev = &mut self.devices[d];
        // Mutant break_reset_scope: the reset reaches only the first
        // ring and the first queue.
        let reach = if cfg!(break_reset_scope) { 1 } else { usize::MAX };
        for ring in dev.rings.iter_mut().take(reach) {
            // Rule 19: the reset replaces each ring, so its unread
            // entries are gone. Mutant break_reset_rings: keep them.
            if !cfg!(break_reset_rings) {
                ring.entries.clear();
            }
            ring.epoch += 1;
        }
        let mut commands = Vec::new();
        for q in dev.queues.iter_mut().take(reach) {
            q.deleted = None;
            commands.extend(q.tags.iter_mut().filter_map(|t| t.1.take()));
        }
        Ok(self.retire_all(d, commands))
    }

    fn retire_all(&mut self, d: usize, commands: Vec<Command>) -> Vec<Lost> {
        for c in &commands {
            self.release_if_unused(d, c.iova);
        }
        commands.into_iter().map(|c| Lost { queue: c.queue, cid: c.cid, op: c.op, payload: c.payload }).collect()
    }

    pub fn epoch(&self, d: usize, ring: usize) -> Result<u32, Refused> {
        let device = self.device(d)?;
        device.ring(ring).map(|ring| device.rings[ring].epoch)
    }

    /// The number of a device's outstanding commands.
    pub fn outstanding(&self, d: usize) -> Result<usize, Refused> {
        Ok(self.device(d)?.commands().count())
    }

    /// I/O addresses that no mapping holds but an outstanding command
    /// names.
    pub fn quarantined(&self, d: usize) -> Result<Vec<u64>, Refused> {
        let mut held: Vec<u64> = self.device(d)?.commands().map(|c| c.iova).filter(|&a| !self.is_mapped(d, a)).collect();
        held.sort();
        held.dedup();
        Ok(held)
    }

    /// The root region's physical memory, for the oracle of the property
    /// test in properties.rs. It is not an operation of the model.
    #[allow(dead_code)]
    pub fn physical(&self) -> &[u8] {
        &self.memory
    }

    /// What the IOMMU does with a device access: translate the I/O
    /// address through the device's domain and check the entry's rights.
    fn translate(&self, d: usize, iova: u64, offset: usize, len: usize, right: Rights) -> Result<usize, Refused> {
        let device = self.device(d)?;
        let &(_, base, rights) = device.iommu.iter().find(|e| e.0 == iova).ok_or(Refused::Fault)?;
        if !rights.contains(right) {
            return Err(Refused::Fault);
        }
        match offset.checked_add(len) {
            Some(end) if end <= FRAME => Ok(base - ROOT_BASE + offset),
            _ => Err(Refused::Fault),
        }
    }

    /// The device reads memory through its IOMMU domain.
    pub fn dma_read(&self, d: usize, iova: u64, offset: usize, len: usize) -> Result<Vec<u8>, Refused> {
        let at = self.translate(d, iova, offset, len, Rights::READ)?;
        Ok(self.memory[at..at + len].to_vec())
    }

    /// The device writes memory through its IOMMU domain.
    pub fn dma_write(&mut self, d: usize, iova: u64, offset: usize, bytes: &[u8]) -> Result<(), Refused> {
        let at = self.translate(d, iova, offset, bytes.len(), Rights::WRITE)?;
        self.memory[at..at + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
}
