// Capability model with devices (R06, I06, I15), item 3 of the
// capability-layer step. It folds the fixed device runtime
// (containment.rs) into the item 2 capability model (capabilities.rs).
// A device mapping is a capability: the child of the frame capability it
// maps. An outstanding command holds its key and its I/O address, not its
// frame. Rules 1 to 11 are item 2's, copied without their mutants. Rules 12
// to 19 are this item's; the README's table gives their sources
// (README.md#item-3-devices-in-the-capability-model). No unsafe code.
//
// Each of rules 12 to 19 has one or more mutants: building with
// `--cfg break_<name>` undoes that rule, or one part of it, alone.
mod caps {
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
            let free = if reset { 0 } else { cap.watermark };
            if bits > region_bits || (1usize << region_bits) - free < 1 << bits {
                return Err(Refused::NotEnoughMemory);
            }
            let slot = self.free_slot(s)?;
            if reset {
                let at = cap.object.base - ROOT_BASE;
                self.memory[at..at + cap.watermark].fill(0);
                note(Event::Reset { base: cap.object.base, len: cap.watermark });
            }
            let start = align_up(cap.object.base + free, bits);
            let watermark = start + (1 << bits) - cap.object.base;
            self.cap_mut(s, untyped)?.watermark = watermark;
            let object = self.object(kind, start);
            let id = self.id();
            self.cspaces[s][slot] = Some(Cap { id, parent: Some(cap.id), object, rights: Rights::ALL, badge: 0, watermark: 0, mapped: None });
            Ok(slot)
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
                Kind::Untyped { .. } => {
                    if self.has_children(source.id) {
                        return Err(Refused::RevokeFirst);
                    }
                }
                // Requested rights above the source's are silently dropped
                // (objecttype.c, maskCapRights). An x86 frame has no
                // write-only form: without Read, a frame capability is
                // kernel-only and can neither read nor write (x86 vspace.c,
                // maskVMRights).
                _ => {
                    let mut kept = source.rights & rights;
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
            if let Kind::Untyped { bits } = source.object.kind {
                self.cap_mut(s, src)?.watermark = 1 << bits;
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
            if !cspace.iter().flatten().any(|cap| cap.object.id == endpoint && cap.rights.contains(Rights::READ)) {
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
                    child.parent = cap.parent;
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
}

use caps::{take_trace, Done, Event, Kind, Mapping, Op, Refused, Rights, Space};

fn main() {
    // Subject 0 holds the root untyped region and, in slot 2, device 0,
    // whose two submission queues complete on ring 0. Subject 1 drives the
    // device.
    let mut s = Space::boot_with_devices(2, 12, &[(&[0, 0], 4)]);
    let u = s.retype(0, 0, Kind::Untyped { bits: 14 }).unwrap();
    let f = s.retype(0, u, Kind::Frame).unwrap();
    s.write(0, f, 0, &[1, 2, 3]).unwrap();

    // Subject 0 gives the driver the device and a copy of its frame. The
    // driver maps its copy, and the device reads the frame.
    let dev = s.transfer(0, 1, 2, 1).unwrap();
    let share = s.derive(0, f, Rights::READ | Rights::WRITE, None).unwrap();
    let f1 = s.transfer(0, 1, share, 1).unwrap();
    let m = s.map(1, dev, f1).unwrap();
    assert_eq!(s.inspect(1, m).map(|v| v.mapped), Ok(Some(Mapping { device: 0, iova: 0x1000 })));
    let a = 0x1000;
    assert_eq!(s.dma_read(0, a, 0, 3), Ok(vec![1, 2, 3]));
    println!("ok: the driver mapped its copy of the frame at {:#x}", a);

    // The driver submits a write and a read through the mapping. Subject 0
    // then revokes its frame: the driver's copy and mapping go, and the
    // device can no longer reach the frame.
    let write = s.submit(1, dev, m, 0, Op::Write).unwrap();
    let read = s.submit(1, dev, m, 1, Op::Read).unwrap();
    take_trace();
    s.revoke(0, f).unwrap();
    assert_eq!(s.inspect(1, m), Err(Refused::EmptySlot));
    assert_eq!(s.dma_write(0, a, 0, &[9]), Err(Refused::Fault));
    println!("ok: revoking the frame removed the driver's mapping");

    // The frame is reclaimed although both commands are outstanding: the
    // next retype resets the region and zeroes it. The commands' I/O
    // address stays quarantined, so a new mapping gets another one.
    s.delete(0, f).unwrap();
    let g = s.retype(0, u, Kind::Frame).unwrap();
    assert_eq!(s.inspect(0, g).map(|v| v.base), Ok(0x10_0000));
    assert_eq!(s.read(0, g, 0, 3), Ok(vec![0, 0, 0]));
    assert_eq!(take_trace(), [Event::Unmapped { device: 0, iova: a }, Event::Reset { base: 0x10_0000, len: 0x1000 }]);
    assert_eq!(s.quarantined(0), Ok(vec![a]));
    let mg = s.map(0, 2, g).unwrap();
    assert_eq!(s.inspect(0, mg).map(|v| v.mapped), Ok(Some(Mapping { device: 0, iova: 0x2000 })));
    println!("ok: the frame was reclaimed after invalidation, {:#x} held for 2 commands", a);

    // The read completes. The write never does, so a supervisor deletes
    // queue 0, which releases the address and returns the write's bytes.
    s.post(0, 0, 1, read).unwrap();
    assert_eq!(s.reap(0, 0), Ok(vec![Ok(Done { queue: 1, cid: read })]));
    assert_eq!(s.quarantined(0), Ok(vec![a]));
    let lost = s.delete_queue(0, 2, 0).unwrap();
    assert_eq!(lost.len(), 1);
    assert_eq!((lost[0].queue, lost[0].cid, lost[0].op), (0, write, Op::Write));
    assert_eq!(lost[0].payload.as_ref().map(|p| &p[..3]), Some(&[1, 2, 3][..]));
    assert_eq!(s.quarantined(0), Ok(vec![]));
    println!("ok: deleting queue 0 released {:#x} and returned the write's bytes", a);

    // Queue 0 shares ring 0, so it returns only after the ring drains. It
    // then reuses the lost write's key.
    assert_eq!(s.recreate_queue(0, 2, 0), Err(Refused::RingNotDrained));
    let epoch = s.epoch(0, 0).unwrap();
    assert_eq!(s.reap(0, 0), Ok(vec![]));
    assert_eq!(s.epoch(0, 0), Ok(epoch + 1));
    s.recreate_queue(0, 2, 0).unwrap();
    let again = s.submit(0, 2, mg, 0, Op::Write).unwrap();
    assert_eq!(again, write);
    println!("ok: queue 0 returned after its ring drained and reused the key");

    // A controller reset retires every queue's commands and replaces the
    // ring, so an entry posted but not yet read is discarded with it.
    s.post(0, 0, 0, again).unwrap();
    let lost = s.controller_reset(0, 2).unwrap();
    assert_eq!(lost.iter().map(|l| (l.queue, l.cid)).collect::<Vec<_>>(), [(0, again)]);
    assert_eq!(s.reap(0, 0), Ok(vec![]));
    assert_eq!(s.outstanding(0), Ok(0));
    println!("ok: the controller reset discarded the unread completion");

    // Compiles and runs: a failed driver that can write ring 0 reports a
    // command the device has not finished. The frame stays protected, but
    // the command's I/O address becomes reusable.
    #[cfg(forged_completion)]
    let mg = {
        let cid = s.submit(0, 2, mg, 0, Op::Read).unwrap();
        s.delete(0, mg).unwrap();
        assert_eq!(s.quarantined(0), Ok(vec![0x2000]));
        s.post(0, 0, 0, cid).unwrap();
        let _ = s.reap(0, 0);
        let again = s.map(0, 2, g).unwrap();
        assert_eq!(s.inspect(0, again).map(|v| v.mapped), Ok(Some(Mapping { device: 0, iova: 0x2000 })));
        println!("forged completion accepted: address reused");
        again
    };

    // End of the run, with the device still present: subject 0 revokes the
    // untyped region. The last mapping is removed and invalidated before
    // the region can reset, and the address of a command still outstanding
    // stays held. Dropping `Space` afterwards discards the simulated device
    // with it, so shutdown with a device that outlives the model is not
    // modelled.
    let _ = s.submit(0, 2, mg, 1, Op::Read).unwrap();
    take_trace();
    s.revoke(0, u).unwrap();
    assert_eq!(s.dma_read(0, 0x2000, 0, 1), Err(Refused::Fault));
    assert_eq!(s.quarantined(0), Ok(vec![0x2000]));
    s.retype(0, u, Kind::Frame).unwrap();
    assert_eq!(take_trace(), [Event::Unmapped { device: 0, iova: 0x2000 }, Event::Reset { base: 0x10_0000, len: 0x1000 }]);
    println!("ok: revoking the region removed the last mapping before its reset, 0x2000 held");
}

// One test per rule. Addresses are literals: the root region starts at
// 0x10_0000, a frame is 0x1000 bytes and an endpoint 0x10.
#[cfg(test)]
mod rules {
    use super::caps::{Kind, Refused, Rights, Space, STALE};

    const UNTYPED_16K: Kind = Kind::Untyped { bits: 14 };

    fn base(s: &Space, subject: usize, slot: usize) -> usize {
        s.inspect(subject, slot).unwrap().base
    }

    /// Rule 1. Requested rights above the source's are silently dropped
    /// (seL4 maskCapRights), so no chain of copies regains a right. A frame
    /// capability without Read cannot write either, as on seL4 x86.
    #[test]
    fn rule01_derived_rights_never_grow() {
        let mut s = Space::boot(1, 8);
        let f = s.retype(0, 0, Kind::Frame).unwrap();
        let ro = s.derive(0, f, Rights::READ, None).unwrap();
        let again = s.derive(0, ro, Rights::READ | Rights::WRITE, None).unwrap();
        assert_eq!(s.inspect(0, again).unwrap().rights, Rights::READ, "a copy of a read-only copy regained write");
        assert_eq!(s.write(0, again, 0, &[1]), Err(Refused::NoRight));
        assert_eq!(s.write(0, ro, 0, &[1]), Err(Refused::NoRight));
        s.write(0, f, 0, &[7]).unwrap();
        assert_eq!(s.read(0, again, 0, 1), Ok(vec![7]));
        let wo = s.derive(0, f, Rights::WRITE, None).unwrap();
        assert_eq!(s.read(0, wo, 0, 1), Err(Refused::NoRight));
        assert_eq!(s.write(0, wo, 0, &[1]), Err(Refused::NoRight), "a write-only frame capability could write");
        assert!(!s.inspect(0, wo).unwrap().rights.contains(Rights::WRITE));
        assert_eq!(s.read(0, f, 0, 1), Ok(vec![7]));
    }

    /// Rule 2. A badge is set once, by minting an unbadged endpoint
    /// capability. Copies keep it and no later mint changes it.
    #[test]
    fn rule02_badge_is_set_once() {
        let mut s = Space::boot(1, 8);
        let ep = s.retype(0, 0, Kind::Endpoint).unwrap();
        let five = s.derive(0, ep, Rights::ALL, Some(5)).unwrap();
        assert_eq!(s.inspect(0, five).unwrap().badge, 5);
        assert_eq!(s.derive(0, five, Rights::ALL, Some(6)), Err(Refused::BadgeSet), "a badged capability was re-badged");
        let copy = s.derive(0, five, Rights::ALL, None).unwrap();
        assert_eq!(s.inspect(0, copy).unwrap().badge, 5);
        assert_eq!(s.derive(0, copy, Rights::ALL, Some(6)), Err(Refused::BadgeSet));
        // Only endpoints carry badges.
        let f = s.retype(0, 0, Kind::Frame).unwrap();
        assert_eq!(s.derive(0, f, Rights::ALL, Some(1)), Err(Refused::WrongType));
    }

    /// Rule 3. Revoke deletes every descendant, at any depth and in any
    /// subject's slots, and nothing else. In the model every copy is a
    /// child of its source, so revoking a plain copy also deletes the copies
    /// made from it. seL4 would delete nothing there (README, "Where the
    /// model departs from seL4"); revoking a retyped or untyped capability
    /// behaves the same in both.
    #[test]
    fn rule03_revoke_deletes_every_descendant() {
        let mut s = Space::boot(2, 16);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let f = s.retype(0, u, Kind::Frame).unwrap();
        let f1 = s.derive(0, f, Rights::ALL, None).unwrap();
        let f2 = s.derive(0, f1, Rights::READ, None).unwrap();
        let given = s.transfer(0, 1, f2, 1).unwrap();
        let sibling = s.derive(0, f, Rights::READ, None).unwrap();
        let other = s.retype(0, u, Kind::Frame).unwrap();
        // Model only: revoking the plain copy f1 reaches f2 and subject 1's
        // copy of f2, and leaves f1, its source and its sibling.
        s.revoke(0, f1).unwrap();
        for (subject, slot) in [(0, f2), (1, given)] {
            assert_eq!(s.inspect(subject, slot), Err(Refused::EmptySlot), "a copy made from the revoked copy survived in subject {} slot {}", subject, slot);
        }
        for (subject, slot) in [(0, f1), (0, f), (0, sibling)] {
            assert!(s.inspect(subject, slot).is_ok(), "revoking a copy deleted subject {} slot {}", subject, slot);
        }
        // Rebuild the chain below f1, then revoke the retyped capability.
        let f2 = s.derive(0, f1, Rights::READ, None).unwrap();
        let given = s.transfer(0, 1, f2, 1).unwrap();
        s.revoke(0, f).unwrap();
        for (subject, slot) in [(0, f1), (0, f2), (0, sibling), (1, given)] {
            assert_eq!(s.inspect(subject, slot), Err(Refused::EmptySlot), "descendant in subject {} slot {} survived", subject, slot);
        }
        // The revoked capability, its ancestors, its sibling and subject 1's
        // inbox capability remain.
        for (subject, slot) in [(0, f), (0, u), (0, 0), (0, other), (1, 0)] {
            assert!(s.inspect(subject, slot).is_ok(), "subject {} slot {} was deleted", subject, slot);
        }
        // Revoking the untyped reaches objects retyped from it and their copies.
        let copy = s.derive(0, other, Rights::READ, None).unwrap();
        s.revoke(0, u).unwrap();
        for slot in [f, other, copy] {
            assert_eq!(s.inspect(0, slot), Err(Refused::EmptySlot));
        }
        assert!(s.inspect(0, u).is_ok());
    }

    /// Rule 4. Deleting a capability keeps its children in the derivation
    /// tree, under its parent. The untyped still counts them, and revoking
    /// it still reaches them.
    #[test]
    fn rule04_delete_keeps_children_in_the_tree() {
        let mut s = Space::boot(1, 8);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let f = s.retype(0, u, Kind::Frame).unwrap();
        s.write(0, f, 0, &[9]).unwrap();
        let copy = s.derive(0, f, Rights::ALL, None).unwrap();
        s.delete(0, f).unwrap();
        assert_eq!(s.read(0, copy, 0, 1), Ok(vec![9]));
        // The copy still holds the frame, so the next retype must not reset
        // the region under it.
        let g = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, g), 0x10_1000, "retype reset the region while a copy of its frame was live");
        assert_eq!(s.read(0, copy, 0, 1), Ok(vec![9]));
        s.revoke(0, u).unwrap();
        assert_eq!(s.inspect(0, copy), Err(Refused::EmptySlot), "revoking the untyped missed the orphaned copy");
    }

    /// Rule 5. While an untyped region has children, retype allocates past
    /// the watermark only. Freed bytes are not reused, even when the region
    /// past the watermark is full, so fresh memory is always zero.
    #[test]
    fn rule05_allocation_only_past_the_watermark() {
        let mut s = Space::boot(1, 8);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let a = s.retype(0, u, Kind::Frame).unwrap();
        let b = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!((base(&s, 0, a), base(&s, 0, b)), (0x10_0000, 0x10_1000));
        s.write(0, a, 0, &[1, 2, 3]).unwrap();
        s.delete(0, a).unwrap();
        let c = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, c), 0x10_2000, "retype reused a freed frame while the region had children");
        assert_eq!(s.read(0, c, 0, 3), Ok(vec![0, 0, 0]));
        let d = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, d), 0x10_3000);
        // a's frame is free, but b, c and d remain.
        assert_eq!(s.retype(0, u, Kind::Frame), Err(Refused::NotEnoughMemory));
    }

    /// Rule 6. Once no children remain, the next retype resets the
    /// watermark and zeroes everything below it. A retype with children
    /// never resets.
    #[test]
    fn rule06_reset_only_without_children() {
        let mut s = Space::boot(1, 8);
        // Boot memory is stale until the first retype resets the root region.
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let a = s.retype(0, u, Kind::Frame).unwrap();
        let b = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(s.read(0, b, 0x800, 1), Ok(vec![0]), "boot memory was not zeroed: {:#x} remains", STALE);
        s.write(0, a, 0, &[1, 2, 3]).unwrap();
        s.write(0, b, 0, &[4, 5, 6]).unwrap();
        s.revoke(0, u).unwrap();
        let c = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, c), 0x10_0000, "the region was not reset once its children were gone");
        assert_eq!(s.read(0, c, 0, 3), Ok(vec![0, 0, 0]), "reset left the old bytes");
        s.write(0, c, 0, &[7]).unwrap();
        let d = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, d), 0x10_1000, "the region was reset while c was live");
        assert_eq!(s.read(0, d, 0, 3), Ok(vec![0, 0, 0]));
        assert_eq!(s.read(0, c, 0, 1), Ok(vec![7]));
    }

    /// Rule 7. An untyped capability with children cannot be copied
    /// (seL4_RevokeFirst). A copy would have no children of its own, so
    /// its first retype would reset the region under the live objects.
    #[test]
    fn rule07_untyped_with_children_cannot_be_copied() {
        let mut s = Space::boot(2, 8);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let f = s.retype(0, u, Kind::Frame).unwrap();
        s.write(0, f, 0, &[3]).unwrap();
        if let Ok(copy) = s.derive(0, u, Rights::ALL, None) {
            let x = s.retype(0, copy, Kind::Frame).unwrap();
            assert_ne!(base(&s, 0, x), base(&s, 0, f), "a copy of the untyped allocated over a live frame");
            assert_eq!(s.read(0, f, 0, 1), Ok(vec![3]), "a copy of the untyped zeroed a live frame");
        }
        assert_eq!(s.derive(0, u, Rights::ALL, None), Err(Refused::RevokeFirst));
        assert_eq!(s.transfer(0, 1, u, 1), Err(Refused::RevokeFirst));
        s.delete(0, f).unwrap();
        assert!(s.derive(0, u, Rights::ALL, None).is_ok());
    }

    /// Rule 8. Copying an untyped capability marks the source full (seL4
    /// setUntypedCapAsFull). The source cannot allocate while the copy
    /// exists, and resets once the copy and its children are gone. The copy
    /// keeps the source's watermark, so its first reset clears the bytes the
    /// source's deleted objects left behind.
    #[test]
    fn rule08_untyped_copy_marks_the_source_full() {
        let mut s = Space::boot(1, 8);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let copy = s.derive(0, u, Rights::ALL, None).unwrap();
        let a = s.retype(0, copy, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, a), 0x10_0000);
        s.write(0, a, 0, &[1]).unwrap();
        if let Ok(b) = s.retype(0, u, Kind::Frame) {
            assert_ne!(base(&s, 0, b), 0x10_0000, "the source allocated over its copy's frame");
        }
        assert_eq!(s.retype(0, u, Kind::Frame), Err(Refused::NotEnoughMemory));
        assert_eq!(s.read(0, a, 0, 1), Ok(vec![1]));
        s.delete(0, a).unwrap();
        s.delete(0, copy).unwrap();
        let b = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, b), 0x10_0000);
        assert_eq!(s.read(0, b, 0, 1), Ok(vec![0]));
        // Delete b's only capability, so u is childless with bytes used
        // below its watermark. A copy made now inherits that watermark.
        s.write(0, b, 0, &[2]).unwrap();
        s.delete(0, b).unwrap();
        let copy = s.derive(0, u, Rights::ALL, None).unwrap();
        let c = s.retype(0, copy, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, c), 0x10_0000);
        assert_eq!(s.read(0, c, 0, 1), Ok(vec![0]), "a copy's first reset left the bytes its source had used");
        assert_eq!(s.retype(0, u, Kind::Frame), Err(Refused::NotEnoughMemory));
    }

    /// Rule 9. A capability crosses to another subject only over an
    /// endpoint capability with the Write and Grant rights, and only to a
    /// subject that holds a Read capability to the same endpoint. It arrives
    /// with the rights it has in the sender's slot: to pass fewer, the
    /// sender derives a restricted copy first, as in seL4.
    #[test]
    fn rule09_transfer_needs_grant_and_a_receiver() {
        // Subject 0 holds all rights to inboxes 1 to 3 in slots 1 to 3. It
        // sends subject 1 three capabilities to inbox 2, with Write, Grant,
        // and both, and a frame capability with all rights.
        let mut s = Space::boot(4, 12);
        let f = s.retype(0, 0, Kind::Frame).unwrap();
        let w = s.derive(0, 2, Rights::WRITE, None).unwrap();
        let g = s.derive(0, 2, Rights::GRANT, None).unwrap();
        let wg = s.derive(0, 2, Rights::WRITE | Rights::GRANT, None).unwrap();
        let send2 = s.transfer(0, 1, w, 1).unwrap();
        let grant_only2 = s.transfer(0, 1, g, 1).unwrap();
        let grant2 = s.transfer(0, 1, wg, 1).unwrap();
        let f1 = s.transfer(0, 1, f, 1).unwrap();
        assert_eq!(s.inspect(1, send2).unwrap().rights, Rights::WRITE, "delivery changed the rights of the sent capability");
        assert_eq!(s.inspect(1, f1).unwrap().rights, Rights::ALL);
        // Subject 2's first free slot is 1. It stays empty after each refusal.
        assert_eq!(s.transfer(1, send2, f1, 2), Err(Refused::NoRight), "a capability crossed without Grant");
        assert_eq!(s.inspect(2, 1), Err(Refused::EmptySlot));
        assert_eq!(s.transfer(1, grant_only2, f1, 2), Err(Refused::NoRight), "a capability crossed without Write");
        assert_eq!(s.inspect(2, 1), Err(Refused::EmptySlot));
        let ro = s.derive(1, f1, Rights::READ, None).unwrap();
        let got = s.transfer(1, grant2, ro, 2).unwrap();
        assert_eq!(s.inspect(2, got).unwrap().rights, Rights::READ);
        assert_eq!(s.write(2, got, 0, &[1]), Err(Refused::NoRight));
        // Subject 3 holds no capability to inbox 2, so it cannot receive there.
        assert_eq!(s.transfer(1, grant2, ro, 3), Err(Refused::NotReceiver), "a capability reached a subject that cannot receive on the endpoint");
        assert_eq!(s.inspect(3, 1), Err(Refused::EmptySlot));
        // A capability to inbox 2 without Read does not make subject 3 a
        // receiver. Subject 0 sends it over inbox 3, into subject 3's slot 1.
        let no_read = s.derive(0, 2, Rights::WRITE | Rights::GRANT, None).unwrap();
        assert_eq!(s.transfer(0, 3, no_read, 3), Ok(1));
        assert_eq!(s.transfer(1, grant2, ro, 3), Err(Refused::NotReceiver), "a capability reached a subject holding the endpoint without Read");
        assert_eq!(s.inspect(3, 2), Err(Refused::EmptySlot));
        // Only an endpoint carries capabilities.
        assert_eq!(s.transfer(1, f1, f1, 2), Err(Refused::WrongType));
    }

    /// Rule 10. An object is aligned to its own size, so retype rounds the
    /// watermark up before allocating (seL4 alignUp).
    #[test]
    fn rule10_objects_are_aligned_to_their_size() {
        let mut s = Space::boot(1, 8);
        let e = s.retype(0, 0, Kind::Endpoint).unwrap();
        let f = s.retype(0, 0, Kind::Frame).unwrap();
        let e2 = s.retype(0, 0, Kind::Endpoint).unwrap();
        assert_eq!(base(&s, 0, e), 0x10_0000);
        assert_eq!(base(&s, 0, f), 0x10_1000, "a frame was placed off its 4 KiB alignment");
        assert_eq!(base(&s, 0, e2), 0x10_2000);
    }

    /// Rule 11. Reads and writes go through a frame capability and stay
    /// inside that frame.
    #[test]
    fn rule11_access_stays_inside_the_frame() {
        let mut s = Space::boot(1, 8);
        let a = s.retype(0, 0, Kind::Frame).unwrap();
        let b = s.retype(0, 0, Kind::Frame).unwrap();
        let e = s.retype(0, 0, Kind::Endpoint).unwrap();
        s.write(0, b, 0, &[5]).unwrap();
        assert_eq!(s.write(0, a, 0xfff, &[1, 2]), Err(Refused::OutOfRange), "a write crossed into the next frame");
        assert_eq!(s.read(0, b, 0, 1), Ok(vec![5]));
        assert_eq!(s.read(0, a, 0x1000, 1), Err(Refused::OutOfRange));
        assert_eq!(s.write(0, a, usize::MAX, &[1]), Err(Refused::OutOfRange));
        s.write(0, a, 0xfff, &[1]).unwrap();
        assert_eq!(s.read(0, a, 0xfff, 1), Ok(vec![1]));
        assert_eq!(s.write(0, e, 0, &[1]), Err(Refused::WrongType));
        assert_eq!(s.read(0, e, 0, 1), Err(Refused::WrongType));
    }
}

// One test per device rule, numbered after item 2's. Each test exercises
// only its own rule's failure, so that each mutant fails its own test
// alone. Device 0's capability is in subject 0's slot `subjects`.
#[cfg(test)]
mod device_rules {
    use super::caps::{take_trace, Done, Event, Kind, Lost, Mapping, Op, Refused, Rights, Space};

    const UNTYPED_16K: Kind = Kind::Untyped { bits: 14 };

    fn base(s: &Space, subject: usize, slot: usize) -> usize {
        s.inspect(subject, slot).unwrap().base
    }

    fn iova(s: &Space, subject: usize, slot: usize) -> u64 {
        s.inspect(subject, slot).unwrap().mapped.unwrap().iova
    }

    /// Rule 12. A mapping is a capability, the child of the frame capability
    /// it maps, so it holds the frame like any other descendant: the
    /// region does not reset under it, and revoking an ancestor removes it.
    /// Revoking the mapping capability itself removes only its descendants,
    /// so the mapping stays. A copy of a mapping capability is an unmapped
    /// frame capability.
    #[test]
    fn rule12_a_mapping_is_a_child_of_its_frame() {
        // Subject 0 gives subject 1 the device and a copy of a frame.
        let mut s = Space::boot_with_devices(2, 12, &[(&[0], 4)]);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let f = s.retype(0, u, Kind::Frame).unwrap();
        let dev = s.transfer(0, 1, 2, 1).unwrap();
        let f1 = s.transfer(0, 1, f, 1).unwrap();
        let m = s.map(1, dev, f1).unwrap();
        assert_eq!(s.inspect(1, m).unwrap().mapped, Some(Mapping { device: 0, iova: 0x1000 }));
        let copy = s.derive(1, m, Rights::ALL, None).unwrap();
        assert_eq!(s.inspect(1, copy).unwrap().mapped, None, "a copy of a mapping capability carried the mapping");
        s.delete(1, copy).unwrap();
        // Review: the mapping hangs under the very copy given to `map`.
        // Subject 1 maps two plain copies of f1. Revoking a mapping
        // capability leaves it mapped. Revoking copy a removes a's mapping
        // and leaves b's.
        let fa = s.derive(1, f1, Rights::ALL, None).unwrap();
        let fb = s.derive(1, f1, Rights::ALL, None).unwrap();
        let ma = s.map(1, dev, fa).unwrap();
        let mb = s.map(1, dev, fb).unwrap();
        s.revoke(1, ma).unwrap();
        assert!(s.inspect(1, ma).unwrap().mapped.is_some());
        assert!(s.dma_read(0, iova(&s, 1, ma), 0, 1).is_ok());
        s.revoke(1, fa).unwrap();
        assert_eq!(s.inspect(1, ma), Err(Refused::EmptySlot), "revoking the copy given to map left its mapping");
        assert!(s.inspect(1, fa).is_ok());
        assert!(s.inspect(1, mb).unwrap().mapped.is_some(), "revoking one copy removed a sibling's mapping");
        s.delete(1, mb).unwrap();
        s.delete(1, fb).unwrap();
        s.delete(1, fa).unwrap();
        // With every other capability to the frame gone, the mapping still
        // holds it: the next retype goes past the watermark.
        s.delete(1, f1).unwrap();
        s.delete(0, f).unwrap();
        let g = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, g), 0x10_1000, "the region reset under a live device mapping");
        // Revoking the untyped reaches the mapping in subject 1's slots.
        s.revoke(0, u).unwrap();
        assert_eq!(s.inspect(1, m), Err(Refused::EmptySlot), "revoke missed a device mapping");
        assert!(s.inspect(1, dev).is_ok());
    }

    /// Rule 13. Removing a mapping removes the device's translation and
    /// invalidates it before the frame can be reclaimed. Afterwards the
    /// device faults at that I/O address, also once the frame's memory
    /// belongs to a new object.
    #[test]
    fn rule13_removing_a_mapping_invalidates_it() {
        let mut s = Space::boot_with_devices(1, 8, &[(&[0], 4)]);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let f = s.retype(0, u, Kind::Frame).unwrap();
        let m = s.map(0, 1, f).unwrap();
        let a = iova(&s, 0, m);
        s.dma_write(0, a, 0, &[7]).unwrap();
        assert_eq!(s.read(0, f, 0, 1), Ok(vec![7]));
        take_trace();
        s.delete(0, m).unwrap();
        assert_eq!(s.dma_write(0, a, 0, &[8]), Err(Refused::Fault), "the device wrote through a deleted mapping");
        assert_eq!(s.read(0, f, 0, 1), Ok(vec![7]));
        // The frame is reclaimed: the region resets and g takes its place.
        s.delete(0, f).unwrap();
        let g = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, g), 0x10_0000);
        assert_eq!(s.dma_write(0, a, 0, &[9]), Err(Refused::Fault), "the device wrote into a reclaimed frame");
        assert_eq!(s.dma_read(0, a, 0, 1), Err(Refused::Fault));
        assert_eq!(s.read(0, g, 0, 1), Ok(vec![0]));
        assert_eq!(take_trace(), [Event::Unmapped { device: 0, iova: a }, Event::Reset { base: 0x10_0000, len: 0x1000 }]);
    }

    /// Rule 14. The device may read a mapped frame only if the mapping
    /// capability has Read, and write it only if it also has Write, as
    /// seL4's x86 I/O map derives the entry's rights from the frame
    /// capability. A kernel-only frame capability cannot be mapped.
    #[test]
    fn rule14_device_access_follows_the_mapping_rights() {
        let mut s = Space::boot_with_devices(1, 8, &[(&[0], 4)]);
        let f = s.retype(0, 0, Kind::Frame).unwrap();
        s.write(0, f, 0, &[3]).unwrap();
        let ro = s.derive(0, f, Rights::READ, None).unwrap();
        let m = s.map(0, 1, ro).unwrap();
        let a = iova(&s, 0, m);
        assert_eq!(s.dma_read(0, a, 0, 1), Ok(vec![3]));
        assert_eq!(s.dma_write(0, a, 0, &[9]), Err(Refused::Fault), "the device wrote through a read-only mapping");
        assert_eq!(s.read(0, f, 0, 1), Ok(vec![3]));
        let kernel_only = s.derive(0, f, Rights::WRITE, None).unwrap();
        assert_eq!(s.map(0, 1, kernel_only), Err(Refused::NoRight));
        // A mapping made from the full capability lets the device write.
        let rw = s.map(0, 1, f).unwrap();
        s.dma_write(0, iova(&s, 0, rw), 0, &[4]).unwrap();
        assert_eq!(s.read(0, f, 0, 1), Ok(vec![4]));
    }

    /// Rule 15. A command goes to a device only through a mapping into that
    /// device's own domain. Each domain numbers its I/O addresses from
    /// 0x1000, so another device's mapping would name an address that
    /// reaches a different frame. Unknown devices, queues and rings are
    /// refused.
    #[test]
    fn rule15_a_command_uses_a_mapping_on_its_own_device() {
        // Devices 0 and 1 have one queue each, in subject 0's slots 1 and 2.
        let mut s = Space::boot_with_devices(1, 10, &[(&[0], 4), (&[0], 4)]);
        let f = s.retype(0, 0, Kind::Frame).unwrap();
        let g = s.retype(0, 0, Kind::Frame).unwrap();
        let mf = s.map(0, 1, f).unwrap();
        let mg = s.map(0, 2, g).unwrap();
        assert_eq!((iova(&s, 0, mf), iova(&s, 0, mg)), (0x1000, 0x1000));
        assert_eq!(s.submit(0, 2, mf, 0, Op::Read), Err(Refused::WrongDevice), "device 1 took a command through device 0's mapping");
        assert_eq!(s.outstanding(1), Ok(0));
        assert!(s.submit(0, 2, mg, 0, Op::Read).is_ok());
        // Refusals: not a device, not a mapping, unknown numbers.
        assert_eq!(s.submit(0, f, mf, 0, Op::Read), Err(Refused::WrongType));
        assert_eq!(s.submit(0, 1, f, 0, Op::Read), Err(Refused::NotMapped));
        assert_eq!(s.submit(0, 1, mf, 1, Op::Read), Err(Refused::UnknownQueue));
        assert_eq!(s.delete_queue(0, 1, 1), Err(Refused::UnknownQueue));
        assert_eq!(s.recreate_queue(0, 1, 1), Err(Refused::UnknownQueue));
        assert_eq!(s.post(0, 1, 0, 0), Err(Refused::UnknownRing));
        assert_eq!(s.reap(0, 1), Err(Refused::UnknownRing));
        assert_eq!(s.epoch(2, 0), Err(Refused::UnknownDevice));
        assert_eq!(s.dma_read(2, 0x1000, 0, 1), Err(Refused::UnknownDevice));
        assert_eq!(s.retype(0, 0, Kind::Device), Err(Refused::WrongType));
    }

    /// Rule 16. Removing a mapping with commands outstanding releases the
    /// frame but not its I/O address. The address stays out of use until
    /// no outstanding command names it, so the device cannot reach a new
    /// mapping's frame through a command issued for the old one.
    #[test]
    fn rule16_an_io_address_is_held_while_a_command_names_it() {
        let mut s = Space::boot_with_devices(1, 10, &[(&[0], 4)]);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let f = s.retype(0, u, Kind::Frame).unwrap();
        let m = s.map(0, 1, f).unwrap();
        let a = iova(&s, 0, m);
        let first = s.submit(0, 1, m, 0, Op::Read).unwrap();
        let second = s.submit(0, 1, m, 0, Op::Read).unwrap();
        // The driver fails with both commands outstanding. The mapping goes,
        // and with it the last hold on the frame.
        s.delete(0, m).unwrap();
        s.delete(0, f).unwrap();
        assert_eq!(s.quarantined(0), Ok(vec![a]));
        let g = s.retype(0, u, Kind::Frame).unwrap();
        assert_eq!(base(&s, 0, g), 0x10_0000, "an outstanding command held the frame after its mapping was removed");
        let mg = s.map(0, 1, g).unwrap();
        assert_ne!(iova(&s, 0, mg), a, "a new mapping took an I/O address that an outstanding command names");
        // Review: one command retires and the other still names the
        // address, so the allocator must still withhold it.
        s.post(0, 0, 0, first).unwrap();
        assert_eq!(s.reap(0, 0), Ok(vec![Ok(Done { queue: 0, cid: first })]));
        let h = s.retype(0, u, Kind::Frame).unwrap();
        let mh = s.map(0, 1, h).unwrap();
        assert_ne!(iova(&s, 0, mh), a, "the first retirement released an address that the second command names");
        // Once the last command retires, the address is free again.
        s.post(0, 0, 0, second).unwrap();
        assert_eq!(s.reap(0, 0), Ok(vec![Ok(Done { queue: 0, cid: second })]));
        assert_eq!(s.quarantined(0), Ok(vec![]));
        let k = s.retype(0, u, Kind::Frame).unwrap();
        let mk = s.map(0, 1, k).unwrap();
        assert_eq!(iova(&s, 0, mk), a);
    }

    /// Rule 17. A completion retires at most one command: the one its
    /// queue and command identifiers name, if that queue completes on the
    /// ring the entry was read from and the generation bits match.
    #[test]
    fn rule17_a_completion_retires_one_matching_command() {
        // Queue 0 completes on ring 0, queue 1 on ring 1.
        let mut s = Space::boot_with_devices(1, 8, &[(&[0, 1], 4)]);
        let f = s.retype(0, 0, Kind::Frame).unwrap();
        let m = s.map(0, 1, f).unwrap();
        let first = s.submit(0, 1, m, 0, Op::Read).unwrap();
        let second = s.submit(0, 1, m, 0, Op::Read).unwrap();
        // A duplicate completion retires nothing.
        s.post(0, 0, 0, second).unwrap();
        s.post(0, 0, 0, second).unwrap();
        assert_eq!(s.reap(0, 0), Ok(vec![Ok(Done { queue: 0, cid: second }), Err(Refused::UnknownCommand)]));
        // The next command reuses second's tag with the next generation. A
        // late copy of second's completion retires nothing.
        let third = s.submit(0, 1, m, 0, Op::Read).unwrap();
        assert_eq!(third & 0xfff, second & 0xfff);
        s.post(0, 0, 0, second).unwrap();
        assert_eq!(s.reap(0, 0), Ok(vec![Err(Refused::UnknownCommand)]), "a stale completion retired the command that reused its tag");
        // An entry naming queue 1, read from ring 0, retires nothing; the
        // command then completes on its own ring.
        let other = s.submit(0, 1, m, 1, Op::Read).unwrap();
        s.post(0, 0, 1, other).unwrap();
        assert_eq!(s.reap(0, 0), Ok(vec![Err(Refused::UnknownQueue)]), "an entry on the wrong ring retired a command");
        assert_eq!(s.outstanding(0), Ok(3));
        s.post(0, 1, 1, other).unwrap();
        assert_eq!(s.reap(0, 1), Ok(vec![Ok(Done { queue: 1, cid: other })]));
        // Out of order, each once.
        s.post(0, 0, 0, third).unwrap();
        s.post(0, 0, 0, first).unwrap();
        assert_eq!(s.reap(0, 0), Ok(vec![Ok(Done { queue: 0, cid: third }), Ok(Done { queue: 0, cid: first })]));
        assert_eq!(s.outstanding(0), Ok(0));
    }

    /// Rule 18. Queues 0 and 1 share ring 0, and queue 2 completes on
    /// ring 1. A completion that queue 1 posted before its deletion
    /// finished is still unread, so queue 1 returns, and reuses its keys,
    /// only once ring 0 has been drained. Draining ring 1 does not count.
    #[test]
    fn rule18_a_deleted_queue_waits_for_its_ring() {
        let mut s = Space::boot_with_devices(1, 8, &[(&[0, 0, 1], 4)]);
        let f = s.retype(0, 0, Kind::Frame).unwrap();
        let m = s.map(0, 1, f).unwrap();
        let old = s.submit(0, 1, m, 1, Op::Read).unwrap();
        s.submit(0, 1, m, 0, Op::Read).unwrap();
        assert_eq!(s.recreate_queue(0, 1, 0), Err(Refused::QueueLive));
        s.post(0, 0, 1, old).unwrap();
        let lost = s.delete_queue(0, 1, 1).unwrap();
        assert_eq!(lost.iter().map(|l| (l.queue, l.cid)).collect::<Vec<_>>(), [(1, old)]);
        assert_eq!(s.submit(0, 1, m, 1, Op::Read), Err(Refused::QueueDeleted));
        assert_eq!(s.recreate_queue(0, 1, 1), Err(Refused::RingNotDrained), "a deleted queue returned while its old completion could still be read");
        // Review: draining another ring leaves queue 1 blocked.
        assert_eq!(s.reap(0, 1), Ok(vec![]));
        assert_eq!(s.recreate_queue(0, 1, 1), Err(Refused::RingNotDrained), "draining an unrelated ring let a deleted queue return");
        // Draining its own ring discards the entry and advances the epoch.
        let epoch = s.epoch(0, 0).unwrap();
        assert_eq!(s.reap(0, 0), Ok(vec![Err(Refused::QueueDeleted)]));
        assert_eq!(s.epoch(0, 0), Ok(epoch + 1));
        s.recreate_queue(0, 1, 1).unwrap();
        let new = s.submit(0, 1, m, 1, Op::Read).unwrap();
        assert_eq!(new, old, "the re-created queue reuses the key");
        assert_eq!(s.outstanding(0), Ok(2));
    }

    /// Rule 19. A controller reset retires the outstanding commands of
    /// every queue, and each lost write returns the whole frame as it was
    /// at submission, even after the frame has been reclaimed and reused.
    /// The reset replaces every ring, so an entry posted before it cannot
    /// retire a command that reuses its key after it.
    #[test]
    fn rule19_reset_evidence_returns_payloads_and_replaces_rings() {
        // Queue 0 completes on ring 0, queue 1 on ring 1.
        let mut s = Space::boot_with_devices(1, 12, &[(&[0, 1], 4)]);
        let u = s.retype(0, 0, UNTYPED_16K).unwrap();
        let w = s.retype(0, u, Kind::Frame).unwrap();
        // Review: distinguishable bytes through the frame's last offset.
        let pattern: Vec<u8> = (0..0x1000).map(|i| (i % 251) as u8 + 1).collect();
        s.write(0, w, 0, &pattern).unwrap();
        let mw = s.map(0, 1, w).unwrap();
        let write = s.submit(0, 1, mw, 0, Op::Write).unwrap();
        // The write's frame is reclaimed and reused by a new frame x.
        s.delete(0, mw).unwrap();
        s.delete(0, w).unwrap();
        let x = s.retype(0, u, Kind::Frame).unwrap();
        s.write(0, x, 0, &[8]).unwrap();
        // A read is outstanding on queue 1. Each command's completion is
        // posted on its own ring but not read before the reset.
        let r = s.retype(0, u, Kind::Frame).unwrap();
        let mr = s.map(0, 1, r).unwrap();
        let read = s.submit(0, 1, mr, 1, Op::Read).unwrap();
        s.post(0, 0, 0, write).unwrap();
        s.post(0, 1, 1, read).unwrap();
        let lost = s.controller_reset(0, 1).unwrap();
        assert_eq!(lost.len(), 2, "the reset did not retire every queue's commands");
        assert_eq!((lost[0].queue, lost[0].cid, lost[0].op), (0, write, Op::Write));
        assert_eq!(lost[0].payload.as_deref(), Some(&pattern[..]), "a lost write did not return the frame it was submitted with");
        assert_eq!(lost[1], Lost { queue: 1, cid: read, op: Op::Read, payload: None });
        // Both keys are reused at once. The entries from before the reset
        // are gone from both rings, so they cannot retire the new commands.
        assert_eq!(s.submit(0, 1, mr, 0, Op::Read), Ok(write));
        assert_eq!(s.submit(0, 1, mr, 1, Op::Read), Ok(read));
        assert_eq!(s.reap(0, 0), Ok(vec![]), "an entry posted before the controller reset was read after it");
        assert_eq!(s.reap(0, 1), Ok(vec![]), "an entry posted on the second ring before the reset was read after it");
        assert_eq!(s.outstanding(0), Ok(2));
        // Replay the write from a new frame.
        let y = s.retype(0, u, Kind::Frame).unwrap();
        s.write(0, y, 0, lost[0].payload.as_ref().unwrap()).unwrap();
        let my = s.map(0, 1, y).unwrap();
        assert!(s.submit(0, 1, my, 0, Op::Write).is_ok());
    }
}
