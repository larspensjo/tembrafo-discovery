// Driver containment model (I15, R08). A trusted runtime owns every DMA buffer,
// device mapping and outstanding command. Clients and drivers hold copyable
// handles, so dropping or forgetting a handle frees nothing. No unsafe code.
//
// Copy of experiments/revocation/containment.rs with the six gaps that the
// owner's review of 2026-12-04 found closed. unfixed.rs shows the gaps failing.
// Revised after the review of 2026-12-05: the runtime owns every frame's
// bytes, results name their command, and ring numbers are names.
mod runtime {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// One IOMMU page. A region is mapped only if its buffer fits one frame.
    pub const FRAME: usize = 0x1000;

    static NEXT_RUNTIME: AtomicU64 = AtomicU64::new(1);

    /// Client handle: issuing runtime, slot index and the slot's generation.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Region {
        runtime: u64,
        index: usize,
        generation: u32,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Op {
        Read,
        Write,
    }

    /// A command the runtime retired on a completion it read from a ring.
    /// The queue and the command identifier that `submit` returned name the
    /// request, even when another command has the same region and bytes.
    #[derive(Debug, PartialEq)]
    pub struct Done {
        pub queue: usize,
        pub cid: u16,
        pub region: Region,
    }

    /// A command retired by reset evidence instead of a completion, named
    /// like `Done`. A write keeps the bytes it was submitted with, so that a
    /// retry-safe write can be replayed after its frame is gone.
    #[derive(Debug, PartialEq)]
    pub struct Lost {
        pub queue: usize,
        pub cid: u16,
        pub region: Region,
        pub op: Op,
        pub payload: Option<Vec<u8>>,
    }

    /// What happened to device mappings and frames, in order. `Freed` is
    /// recorded by the frame's own drop, so no path can free one unrecorded.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Event {
        Unmapped(u64),
        Freed(Region),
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

    /// What a checked teardown did: mappings removed before any buffer was
    /// freed, and the I/O addresses that outstanding commands still name.
    #[derive(Debug, PartialEq)]
    pub struct Teardown {
        pub unmapped: usize,
        pub freed: usize,
        pub quarantined: Vec<u64>,
    }

    #[derive(Debug, PartialEq)]
    pub enum Refused {
        StaleHandle,
        ForeignHandle,
        TooLarge,
        Mapped,
        NotMapped,
        QueueFull,
        UnknownQueue,
        UnknownRing,
        QueueDeleted,
        QueueLive,
        RingNotDrained,
        UnknownCommand,
    }

    /// A frame's bytes, moved into the runtime at creation. They live on the
    /// heap, so they do not move with the slot table, and no caller holds
    /// the storage, so none can release it while a mapping reaches it.
    struct Frame {
        region: Region,
        bytes: Box<[u8]>,
    }

    impl Drop for Frame {
        fn drop(&mut self) {
            note(Event::Freed(self.region));
        }
    }

    struct Slot {
        generation: u32,
        data: Option<Frame>,
        iova: Option<u64>,
    }

    /// Bound at submission: the key that names it, the region, its I/O
    /// address and, for a write, a copy of the bytes the device is to write.
    struct Command {
        queue: usize,
        cid: u16,
        region: Region,
        iova: u64,
        op: Op,
        payload: Option<Vec<u8>>,
    }

    /// A submission queue. Per tag: a 4-bit counter placed in the CID's top
    /// bits, as Linux's NVMe driver does, and the outstanding command, if any.
    /// `deleted` holds its ring's epoch when Delete I/O Submission Queue
    /// finished; the queue's keys stay out of use until that epoch has passed.
    struct Queue {
        ring: usize,
        deleted: Option<u32>,
        tags: Vec<(u16, Option<Command>)>,
    }

    /// A completion ring that several submission queues may share. The device
    /// appends entries and only the runtime reads them. The epoch advances
    /// when the runtime drains the ring or a controller reset replaces it.
    struct Ring {
        name: usize,
        epoch: u32,
        entries: VecDeque<(usize, u16)>,
    }

    pub struct Runtime {
        id: u64,
        slots: Vec<Slot>,
        queues: Vec<Queue>,
        rings: Vec<Ring>,
        free_iovas: Vec<u64>,
        next_iova: u64,
    }

    const TAG_BITS: u16 = 12;
    const TAG_MASK: u16 = (1 << TAG_BITS) - 1;

    impl Runtime {
        /// `queue_rings[q]` names the completion ring of submission queue `q`.
        /// A ring number is a name, not an index: the runtime holds one ring
        /// per distinct name, so any number is valid and none is allocated
        /// unless a queue names it.
        pub fn new(queue_rings: &[usize], depth: usize) -> Runtime {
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
            Runtime {
                id: NEXT_RUNTIME.fetch_add(1, Ordering::Relaxed),
                slots: Vec::new(),
                queues,
                rings,
                free_iovas: Vec::new(),
                next_iova: 0,
            }
        }

        /// The position of the named ring.
        fn ring(&self, name: usize) -> Result<usize, Refused> {
            self.rings.iter().position(|r| r.name == name).ok_or(Refused::UnknownRing)
        }

        /// The bytes move into a frame that the runtime owns.
        pub fn create(&mut self, bytes: Vec<u8>) -> Region {
            let index = match self.slots.iter().position(|s| s.data.is_none()) {
                Some(index) => index,
                None => {
                    self.slots.push(Slot { generation: 0, data: None, iova: None });
                    self.slots.len() - 1
                }
            };
            let region = Region { runtime: self.id, index, generation: self.slots[index].generation };
            self.slots[index].data = Some(Frame { region, bytes: bytes.into_boxed_slice() });
            region
        }

        fn check(&self, r: Region) -> Result<usize, Refused> {
            if r.runtime != self.id {
                return Err(Refused::ForeignHandle);
            }
            match self.slots.get(r.index) {
                Some(s) if s.generation == r.generation && s.data.is_some() => Ok(r.index),
                _ => Err(Refused::StaleHandle),
            }
        }

        fn bytes(&self, i: usize) -> Result<&[u8], Refused> {
            self.slots[i].data.as_ref().map(|f| &*f.bytes).ok_or(Refused::StaleHandle)
        }

        pub fn read(&self, r: Region) -> Result<&[u8], Refused> {
            let i = self.check(r)?;
            self.bytes(i)
        }

        /// Map the region for the device, on a fresh or released I/O address.
        /// A mapping covers one frame, so a longer buffer is refused.
        pub fn map(&mut self, r: Region) -> Result<u64, Refused> {
            let i = self.check(r)?;
            if self.slots[i].iova.is_some() {
                return Err(Refused::Mapped);
            }
            if self.bytes(i)?.len() > FRAME {
                return Err(Refused::TooLarge);
            }
            let iova = match self.free_iovas.pop() {
                Some(iova) => iova,
                None => {
                    self.next_iova += FRAME as u64;
                    self.next_iova
                }
            };
            self.slots[i].iova = Some(iova);
            Ok(iova)
        }

        /// Legal while other commands for the region are outstanding.
        pub fn submit(&mut self, r: Region, queue: usize, op: Op) -> Result<u16, Refused> {
            let i = self.check(r)?;
            let iova = self.slots[i].iova.ok_or(Refused::NotMapped)?;
            let payload = match op {
                Op::Write => Some(self.bytes(i)?.to_vec()),
                Op::Read => None,
            };
            let q = self.queues.get_mut(queue).ok_or(Refused::UnknownQueue)?;
            if q.deleted.is_some() {
                return Err(Refused::QueueDeleted);
            }
            let tag = q.tags.iter().position(|t| t.1.is_none()).ok_or(Refused::QueueFull)?;
            let cid = q.tags[tag].0 << TAG_BITS | tag as u16;
            q.tags[tag].1 = Some(Command { queue, cid, region: r, iova, op, payload });
            Ok(cid)
        }

        /// The device writes a completion entry into a ring: the submission
        /// queue and command identifier of a command it finished. Nothing is
        /// checked here, because whoever can write the ring chooses its contents.
        pub fn post(&mut self, ring: usize, queue: usize, cid: u16) -> Result<(), Refused> {
            let ring = self.ring(ring)?;
            self.rings[ring].entries.push_back((queue, cid));
            Ok(())
        }

        /// The trusted runtime reads every entry in the ring, in order, and
        /// retires at most one command per entry. The ring is then drained and
        /// its epoch advances.
        pub fn reap(&mut self, ring: usize) -> Result<Vec<Result<Done, Refused>>, Refused> {
            let ring = self.ring(ring)?;
            let entries: Vec<(usize, u16)> = self.rings[ring].entries.drain(..).collect();
            let results = entries.into_iter().map(|(queue, cid)| self.retire(ring, queue, cid)).collect();
            self.rings[ring].epoch += 1;
            Ok(results)
        }

        /// Consume exactly one outstanding command, found by the key the device
        /// reported on the ring at position `ring`. Returns that key and the
        /// region bound at submission, which may be stale.
        fn retire(&mut self, ring: usize, queue: usize, cid: u16) -> Result<Done, Refused> {
            let q = match self.queues.get_mut(queue) {
                Some(q) if q.ring == ring => q,
                _ => return Err(Refused::UnknownQueue),
            };
            if q.deleted.is_some() {
                return Err(Refused::QueueDeleted);
            }
            let entry = q.tags.get_mut((cid & TAG_MASK) as usize).ok_or(Refused::UnknownCommand)?;
            if entry.0 != cid >> TAG_BITS {
                return Err(Refused::UnknownCommand);
            }
            let command = entry.1.take().ok_or(Refused::UnknownCommand)?;
            entry.0 = (entry.0 + 1) & 0xf;
            self.release_if_unused(command.iova);
            Ok(Done { queue: command.queue, cid: command.cid, region: command.region })
        }

        /// Stands for clearing the I/O page-table entry, INVALIDATE_IOMMU_PAGES
        /// and a finished COMPLETION_WAIT, with ATS disabled for the device
        /// (AMD IOMMU rev. 3.05, §2.4.1). The address stays out of use while
        /// an outstanding command still names it.
        pub fn unmap(&mut self, r: Region) -> Result<(), Refused> {
            let i = self.check(r)?;
            let iova = self.slots[i].iova.take().ok_or(Refused::NotMapped)?;
            note(Event::Unmapped(iova));
            self.release_if_unused(iova);
            Ok(())
        }

        /// Reclaim the frame. Refused while the device can reach it. Commands
        /// outstanding through an invalidated mapping do not hold the frame.
        pub fn discard(&mut self, r: Region) -> Result<(), Refused> {
            let i = self.check(r)?;
            if self.slots[i].iova.is_some() {
                return Err(Refused::Mapped);
            }
            self.slots[i].generation += 1;
            self.slots[i].data = None;
            Ok(())
        }

        /// Trusted evidence that Delete I/O Submission Queue finished (NVMe 2.3,
        /// §5.3.4). The queue's commands retire and release their I/O addresses.
        /// Completions it posted earlier may still sit in a shared ring, so the
        /// queue's keys wait until that ring is drained or replaced.
        pub fn delete_queue(&mut self, queue: usize) -> Result<Vec<Lost>, Refused> {
            let q = self.queues.get_mut(queue).ok_or(Refused::UnknownQueue)?;
            if q.deleted.is_some() {
                return Err(Refused::QueueDeleted);
            }
            q.deleted = Some(self.rings[q.ring].epoch);
            let commands: Vec<Command> = q.tags.iter_mut().filter_map(|t| t.1.take()).collect();
            Ok(self.retire_all(commands))
        }

        /// Re-create a deleted queue on its ring, once no completion it posted
        /// before deletion can still be read there. A queue that was never
        /// deleted is refused, and its outstanding commands stay outstanding.
        pub fn recreate_queue(&mut self, queue: usize) -> Result<(), Refused> {
            let q = self.queues.get_mut(queue).ok_or(Refused::UnknownQueue)?;
            match q.deleted {
                None => Err(Refused::QueueLive),
                Some(epoch) if self.rings[q.ring].epoch == epoch => Err(Refused::RingNotDrained),
                Some(_) => {
                    q.deleted = None;
                    Ok(())
                }
            }
        }

        /// Trusted evidence of a controller reset: CSTS.RDY = 0 after CC.EN = 0
        /// (NVMe 2.3, §3.7.2). Every I/O queue and ring is gone. Every command
        /// retires, every ring is replaced with a new epoch, and the queues are
        /// re-created on the new rings.
        pub fn controller_reset(&mut self) -> Vec<Lost> {
            for ring in &mut self.rings {
                ring.entries.clear();
                ring.epoch += 1;
            }
            let mut commands = Vec::new();
            for q in &mut self.queues {
                q.deleted = None;
                commands.extend(q.tags.iter_mut().filter_map(|t| t.1.take()));
            }
            self.retire_all(commands)
        }

        fn retire_all(&mut self, commands: Vec<Command>) -> Vec<Lost> {
            for c in &commands {
                self.release_if_unused(c.iova);
            }
            commands
                .into_iter()
                .map(|c| Lost { queue: c.queue, cid: c.cid, region: c.region, op: c.op, payload: c.payload })
                .collect()
        }

        pub fn epoch(&self, ring: usize) -> Result<u32, Refused> {
            self.ring(ring).map(|ring| self.rings[ring].epoch)
        }

        pub fn outstanding(&self, r: Region) -> usize {
            self.commands().filter(|c| c.region == r).count()
        }

        /// I/O addresses that no region maps but an outstanding command names.
        pub fn quarantined(&self) -> Vec<u64> {
            let mut held: Vec<u64> = self.commands().map(|c| c.iova).filter(|&a| !self.mapped(a)).collect();
            held.sort();
            held.dedup();
            held
        }

        /// End of run. Every mapping is removed first, standing for the
        /// invalidation in `unmap`, and only then are the buffers freed. The
        /// addresses that outstanding commands still name are returned: they
        /// must stay unmapped in the device's domain until reset evidence.
        pub fn teardown(mut self) -> Teardown {
            let mut unmapped = 0;
            for slot in &mut self.slots {
                if let Some(iova) = slot.iova.take() {
                    note(Event::Unmapped(iova));
                    unmapped += 1;
                }
            }
            let quarantined = self.quarantined();
            let freed = self.slots.iter_mut().filter_map(|s| s.data.take()).count();
            Teardown { unmapped, freed, quarantined }
        }

        fn commands<'a>(&'a self) -> impl Iterator<Item = &'a Command> + 'a {
            self.queues.iter().flat_map(|q| q.tags.iter()).filter_map(|t| t.1.as_ref())
        }

        fn mapped(&self, iova: u64) -> bool {
            self.slots.iter().any(|s| s.iova == Some(iova))
        }

        fn release_if_unused(&mut self, iova: u64) {
            let named = self.commands().any(|c| c.iova == iova);
            if !named && !self.mapped(iova) && !self.free_iovas.contains(&iova) {
                self.free_iovas.push(iova);
            }
        }
    }

    /// A runtime dropped without `teardown`, for instance by a panic, leaks
    /// every frame a device mapping still reaches instead of freeing it.
    /// The runtime owns the frame, so nothing else can free it either.
    /// Forgetting the runtime leaks everything, which is equally safe.
    impl Drop for Runtime {
        fn drop(&mut self) {
            for slot in &mut self.slots {
                if slot.iova.is_some() {
                    if let Some(frame) = slot.data.take() {
                        std::mem::forget(frame);
                    }
                }
            }
        }
    }
}

use runtime::{take_trace, Done, Event, Lost, Op, Refused, Runtime};

fn main() {
    // Queue 0 completes on ring 0, queue 1 on ring 1.
    let mut rt = Runtime::new(&[0, 1], 4);

    // Children before reclamation. New submissions stay legal while others
    // are outstanding, and the frame stays while the device can reach it.
    let a = rt.create(vec![42]);
    assert_eq!(rt.submit(a, 0, Op::Read), Err(Refused::NotMapped));
    rt.map(a).unwrap();
    let first = rt.submit(a, 0, Op::Read).unwrap();
    let second = rt.submit(a, 0, Op::Write).unwrap();
    std::mem::forget(a); // handles are Copy: forgetting one frees nothing
    assert_eq!(rt.discard(a), Err(Refused::Mapped));
    assert_eq!(rt.read(a), Ok(&[42][..]));
    println!("ok: discard refused with two commands outstanding");

    // Out-of-order and duplicate completions, before and after tag reuse.
    // The device posts entries; the runtime reads them from the ring.
    rt.post(0, 0, second).unwrap();
    rt.post(0, 0, second).unwrap();
    let done_second = Done { queue: 0, cid: second, region: a };
    assert_eq!(rt.reap(0), Ok(vec![Ok(done_second), Err(Refused::UnknownCommand)]));
    let third = rt.submit(a, 0, Op::Read).unwrap();
    assert_eq!(third & 0xfff, second & 0xfff);
    rt.post(0, 0, second).unwrap();
    assert_eq!(rt.reap(0), Ok(vec![Err(Refused::UnknownCommand)]));
    assert_eq!(rt.outstanding(a), 2);
    rt.post(0, 0, first).unwrap();
    rt.post(0, 0, third).unwrap();
    let done_first = Done { queue: 0, cid: first, region: a };
    let done_third = Done { queue: 0, cid: third, region: a };
    assert_eq!(rt.reap(0), Ok(vec![Ok(done_first), Ok(done_third)]));
    rt.unmap(a).unwrap();
    rt.discard(a).unwrap();
    assert_eq!(rt.read(a), Err(Refused::StaleHandle));
    println!("ok: duplicate and out-of-order completions");

    // The old wrong_region: a completion retires the command bound at
    // submission, whichever region the caller had in mind.
    let b = rt.create(vec![1]); // a's slot, next generation
    assert_eq!(rt.read(a), Err(Refused::StaleHandle));
    let c = rt.create(vec![2]);
    let b_iova = rt.map(b).unwrap();
    let c_iova = rt.map(c).unwrap();
    let from_b = rt.submit(b, 1, Op::Read).unwrap();
    let from_c = rt.submit(c, 1, Op::Write).unwrap();
    rt.post(1, 1, from_b).unwrap();
    rt.post(1, 1, 0x0fff).unwrap();
    let done_b = Done { queue: 1, cid: from_b, region: b };
    assert_eq!(rt.reap(1), Ok(vec![Ok(done_b), Err(Refused::UnknownCommand)]));
    assert_eq!(rt.outstanding(c), 1);
    println!("ok: completion goes to the region bound at submission");

    // Driver failure with c's completion unread: invalidate the mapping,
    // release the frame, and keep its I/O address out of use until queue 1's
    // deletion finishes. The write's bytes come back for a replay.
    rt.unmap(c).unwrap();
    rt.discard(c).unwrap();
    assert_eq!(rt.outstanding(c), 1);
    assert_eq!(rt.quarantined(), vec![c_iova]);
    let d = rt.create(vec![3]);
    let d_iova = rt.map(d).unwrap();
    assert_ne!(d_iova, c_iova);
    rt.post(1, 1, from_c).unwrap(); // posted just before the deletion finishes
    let lost = rt.delete_queue(1).unwrap();
    let lost_c = Lost { queue: 1, cid: from_c, region: c, op: Op::Write, payload: Some(vec![2]) };
    assert_eq!(lost, vec![lost_c]);
    assert!(rt.quarantined().is_empty());
    println!("ok: frame released after invalidation, address held until the queue is deleted");

    // Queue 1's keys wait for its ring to drain. The completion left there
    // retires nothing, and the re-created queue then reuses its key.
    assert_eq!(rt.recreate_queue(1), Err(Refused::RingNotDrained));
    let epoch = rt.epoch(1).unwrap();
    assert_eq!(rt.reap(1), Ok(vec![Err(Refused::QueueDeleted)]));
    assert_eq!(rt.epoch(1), Ok(epoch + 1));
    rt.recreate_queue(1).unwrap();
    let pending = rt.submit(d, 1, Op::Read).unwrap();
    let reused = rt.submit(d, 1, Op::Read).unwrap();
    assert_eq!(reused, from_c);
    rt.post(1, 1, reused).unwrap();
    assert_eq!(rt.reap(1), Ok(vec![Ok(Done { queue: 1, cid: reused, region: d })]));
    println!("ok: deleted queue's completion refused, key reused after the drain");

    // A controller reset retires the commands of every queue and replaces
    // every ring, so an entry posted but not yet read is discarded with it.
    rt.post(1, 1, pending).unwrap();
    let lost_d = Lost { queue: 1, cid: pending, region: d, op: Op::Read, payload: None };
    assert_eq!(rt.controller_reset(), vec![lost_d]);
    assert_eq!(rt.reap(1), Ok(vec![]));
    let _ = rt.submit(d, 0, Op::Read).unwrap(); // still outstanding at teardown
    println!("ok: controller reset retired every queue and replaced the rings");

    // Expected compile error E0616: the runtime's fields are private.
    #[cfg(client_frees)]
    let _ = rt.slots.clear();

    // Expected compile error E0451: a handle cannot be forged.
    #[cfg(forge_handle)]
    let _ = runtime::Region { runtime: 1, index: 0, generation: 0 };

    // Expected compile error E0308: a region's bytes move into the runtime,
    // so a caller cannot keep the storage and release it later.
    #[cfg(borrowed_buffer)]
    let _ = {
        let held = vec![7u8];
        rt.create(&held)
    };

    // Compiles and runs: a failed driver that can write the completion ring
    // reports a command the device has not finished. The frame stays
    // protected, but the key and the quarantined address become reusable.
    #[cfg(forged_completion)]
    {
        let f = rt.create(vec![9]);
        let iova = rt.map(f).unwrap();
        let cid = rt.submit(f, 0, Op::Read).unwrap();
        rt.unmap(f).unwrap();
        rt.discard(f).unwrap();
        rt.post(0, 0, cid).unwrap();
        let _ = rt.reap(0);
        let g = rt.create(vec![10]);
        assert_eq!(rt.map(g).unwrap(), iova);
        println!("forged completion accepted: address reused");
        rt.unmap(g).unwrap();
        rt.discard(g).unwrap();
    }

    // Checked teardown: b and d are still mapped, and d's last command is
    // outstanding, so its address stays quarantined. The trace shows every
    // mapping removed before the first frame was freed.
    take_trace();
    let t = rt.teardown();
    assert_eq!(t, runtime::Teardown { unmapped: 2, freed: 2, quarantined: vec![d_iova] });
    let order = [Event::Unmapped(b_iova), Event::Unmapped(d_iova), Event::Freed(b), Event::Freed(d)];
    assert_eq!(take_trace(), order);
    println!("ok: teardown unmapped 2 regions, then freed 2 buffers, {:#x} quarantined", d_iova);
}

// The six gaps, one test each, as ported from unfixed.rs and extended after
// the review of 2026-12-05 (marked "Review"). Build with `rustc --test`.
#[cfg(test)]
mod gaps {
    use super::runtime::{take_trace, Done, Event, Lost, Op, Refused, Runtime, Teardown, FRAME};

    /// Gap 1. Queue 1 shares its completion ring with queue 0. A completion it
    /// posted before Delete I/O Submission Queue finished is still unread.
    #[test]
    fn gap1_deleted_queue_completion_in_shared_ring() {
        let mut rt = Runtime::new(&[0, 0], 4);
        let r = rt.create(vec![1]);
        rt.map(r).unwrap();
        let old = rt.submit(r, 1, Op::Read).unwrap();
        let other = rt.submit(r, 0, Op::Read).unwrap();
        // Review: re-creating a queue that was never deleted is refused, and
        // its outstanding commands stay.
        assert_eq!(rt.recreate_queue(0), Err(Refused::QueueLive));
        assert_eq!(rt.outstanding(r), 2);
        // The device posts old's completion, then the delete of queue 1 finishes.
        rt.post(0, 1, old).unwrap();
        assert_eq!(rt.delete_queue(1).unwrap().len(), 1);
        // Queue 1's keys stay out of use while that completion can still be read.
        assert_eq!(rt.submit(r, 1, Op::Read), Err(Refused::QueueDeleted));
        assert_eq!(rt.recreate_queue(1), Err(Refused::RingNotDrained));
        // Draining the shared ring discards it without retiring anything.
        let epoch = rt.epoch(0).unwrap();
        assert_eq!(rt.reap(0), Ok(vec![Err(Refused::QueueDeleted)]));
        assert_eq!(rt.epoch(0), Ok(epoch + 1));
        rt.recreate_queue(1).unwrap();
        let s = rt.create(vec![2]);
        rt.map(s).unwrap();
        let new = rt.submit(s, 1, Op::Read).unwrap();
        assert_eq!(new, old, "the re-created queue reuses the key");
        // Deleting queue 1 left queue 0's command alone.
        assert_eq!(rt.outstanding(r), 1);
        // A controller reset retires every queue's commands and replaces the
        // ring, discarding an entry the runtime had not read.
        rt.post(0, 0, other).unwrap();
        assert_eq!(rt.controller_reset().len(), 2);
        assert_eq!((rt.outstanding(r), rt.outstanding(s)), (0, 0));
        assert_eq!(rt.epoch(0), Ok(epoch + 2));
        assert_eq!(rt.reap(0), Ok(vec![]));
    }

    /// Gap 2. Queue 1 and ring 1 do not exist; every entry point must refuse them.
    #[test]
    fn gap2_unknown_queue_refused() {
        let mut rt = Runtime::new(&[0], 4);
        let r = rt.create(vec![1]);
        rt.map(r).unwrap();
        assert_eq!(rt.submit(r, 1, Op::Read), Err(Refused::UnknownQueue));
        assert_eq!(rt.delete_queue(1), Err(Refused::UnknownQueue));
        assert_eq!(rt.recreate_queue(1), Err(Refused::UnknownQueue));
        assert_eq!(rt.post(1, 0, 0), Err(Refused::UnknownRing));
        assert_eq!(rt.reap(1), Err(Refused::UnknownRing));
        assert_eq!(rt.epoch(1), Err(Refused::UnknownRing));
        // An entry naming a queue that does not complete on this ring retires nothing.
        rt.post(0, 1, 0).unwrap();
        assert_eq!(rt.reap(0), Ok(vec![Err(Refused::UnknownQueue)]));

        // Review: neither does an entry naming an existing queue that
        // completes on another ring. The command then completes on its own.
        let mut rt = Runtime::new(&[0, 1], 4);
        let r = rt.create(vec![1]);
        rt.map(r).unwrap();
        let cid = rt.submit(r, 1, Op::Read).unwrap();
        rt.post(0, 1, cid).unwrap();
        assert_eq!(rt.reap(0), Ok(vec![Err(Refused::UnknownQueue)]));
        assert_eq!(rt.outstanding(r), 1);
        rt.post(1, 1, cid).unwrap();
        assert_eq!(rt.reap(1), Ok(vec![Ok(Done { queue: 1, cid, region: r })]));

        // Review: ring numbers are names. Numbers between or around the named
        // rings are unknown, the largest number does not overflow, and every
        // queue resolves to its ring.
        let mut rt = Runtime::new(&[usize::MAX, 7, usize::MAX], 4);
        for unnamed in [0, 6, 8] {
            assert_eq!(rt.epoch(unnamed), Err(Refused::UnknownRing));
        }
        let r = rt.create(vec![1]);
        rt.map(r).unwrap();
        let cid = rt.submit(r, 2, Op::Read).unwrap();
        rt.post(usize::MAX, 2, cid).unwrap();
        assert_eq!(rt.reap(usize::MAX), Ok(vec![Ok(Done { queue: 2, cid, region: r })]));
        for queue in 0..3 {
            assert_eq!(rt.delete_queue(queue).map(|lost| lost.len()), Ok(0));
        }
        assert_eq!(rt.reap(7), Ok(vec![]));
    }

    /// Gap 3. A handle works only in the runtime that issued it.
    #[test]
    fn gap3_handle_bound_to_its_runtime() {
        let mut one = Runtime::new(&[0], 4);
        let mut two = Runtime::new(&[0], 4);
        let a = one.create(vec![1]);
        let b = two.create(vec![2]);
        assert_eq!(two.read(a), Err(Refused::ForeignHandle));
        assert_eq!(two.map(a), Err(Refused::ForeignHandle));
        assert_eq!(two.discard(a), Err(Refused::ForeignHandle));
        assert_eq!(two.read(b), Ok(&[2][..]));
        assert_eq!(one.read(a), Ok(&[1][..]));
    }

    /// Gap 4. The run ends with a region mapped and a command outstanding.
    /// Review: the runtime owns each frame, and the frame's own drop records
    /// when it is freed.
    #[test]
    fn gap4_run_end_never_frees_a_mapped_buffer() {
        take_trace();
        let unmapped;
        {
            let mut rt = Runtime::new(&[0], 4);
            let r = rt.create(vec![1]);
            rt.map(r).unwrap();
            rt.submit(r, 0, Op::Read).unwrap();
            unmapped = rt.create(vec![2]);
        }
        // Only the frame that no mapping reaches was freed.
        assert_eq!(take_trace(), [Event::Freed(unmapped)], "ending the run freed a buffer the device can still reach");
        // The checked teardown unmaps first, then frees, and reports the
        // address the outstanding command still names.
        let mut rt = Runtime::new(&[0], 4);
        let r = rt.create(vec![1]);
        let iova = rt.map(r).unwrap();
        rt.submit(r, 0, Op::Read).unwrap();
        let s = rt.create(vec![2]);
        let s_iova = rt.map(s).unwrap();
        assert_eq!(rt.teardown(), Teardown { unmapped: 2, freed: 2, quarantined: vec![iova] });
        // Review: with two mapped regions, the last unmap comes before the
        // first free.
        let order = [Event::Unmapped(iova), Event::Unmapped(s_iova), Event::Freed(r), Event::Freed(s)];
        assert_eq!(take_trace(), order);
    }

    /// Gap 5. A two-frame buffer must not share I/O addresses with the next region.
    #[test]
    fn gap5_mapped_ranges_do_not_overlap() {
        let mut rt = Runtime::new(&[0], 4);
        let a = rt.create(vec![0; 2 * FRAME]);
        let b = rt.create(vec![1]);
        let ia = rt.map(a);
        let ib = rt.map(b).unwrap();
        if let Ok(ia) = ia {
            let end = ia + 2 * FRAME as u64;
            assert!(
                ib >= end || ib + FRAME as u64 <= ia,
                "region a spans {:#x}..{:#x}, which overlaps region b at {:#x}",
                ia, end, ib
            );
        }
        assert_eq!(ia, Err(Refused::TooLarge));
        let c = rt.create(vec![0; FRAME]);
        assert_eq!(rt.map(c), Ok(ib + FRAME as u64));
    }

    /// Gap 6. A write's completion is lost and its frame released. The reset
    /// that retires it must hand back its bytes, so the write can be replayed.
    #[test]
    fn gap6_outstanding_write_keeps_its_payload() {
        let mut rt = Runtime::new(&[0], 4);
        let w = rt.create(vec![5, 6, 7]);
        rt.map(w).unwrap();
        rt.submit(w, 0, Op::Write).unwrap();
        let r = rt.create(vec![0]);
        rt.map(r).unwrap();
        let read = rt.submit(r, 0, Op::Read).unwrap();
        for region in [w, r] {
            rt.unmap(region).unwrap();
            rt.discard(region).unwrap();
        }
        let lost = rt.controller_reset();
        assert_eq!(lost[0].payload, Some(vec![5, 6, 7]));
        assert_eq!(lost[1], Lost { queue: 0, cid: read, region: r, op: Op::Read, payload: None });
        // Replay the write from a new buffer.
        let again = rt.create(lost[0].payload.clone().unwrap());
        rt.map(again).unwrap();
        assert!(rt.submit(again, 0, Op::Write).is_ok());

        // Review: two writes of the same bytes to one region. One completes
        // and a reset retires the other. Each result names its command, so
        // the caller can tell which request finished and which is lost.
        let mut rt = Runtime::new(&[0], 4);
        let w = rt.create(vec![5]);
        rt.map(w).unwrap();
        let first = rt.submit(w, 0, Op::Write).unwrap();
        let second = rt.submit(w, 0, Op::Write).unwrap();
        rt.post(0, 0, second).unwrap();
        assert_eq!(rt.reap(0), Ok(vec![Ok(Done { queue: 0, cid: second, region: w })]));
        let lost_first = Lost { queue: 0, cid: first, region: w, op: Op::Write, payload: Some(vec![5]) };
        assert_eq!(rt.controller_reset(), vec![lost_first]);
    }
}
