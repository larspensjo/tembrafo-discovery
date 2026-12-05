// Driver containment model (I15, R08). A trusted runtime owns every DMA buffer,
// device mapping and outstanding command. Clients and drivers hold copyable
// handles, so dropping or forgetting a handle frees nothing. No unsafe code.
//
// Unfixed copy of experiments/revocation/containment.rs for the capability-layer
// step. One change before any fix: the buffer type is a parameter `B`, so that
// a test can see when the runtime drops a buffer. Behaviour is unchanged. The
// tests at the end show the six gaps the owner's review found on 2026-12-04.
mod runtime {
    /// Client handle: slot index plus the generation it was created in.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Region {
        index: usize,
        generation: u32,
    }

    /// A completion as the trusted runtime reads it: the epoch of the ring it
    /// was read from, then the queue and command identifiers the device wrote.
    #[derive(Clone, Copy, Debug)]
    pub struct Completion {
        pub queue: usize,
        pub epoch: u32,
        pub cid: u16,
    }

    #[derive(Debug, PartialEq)]
    pub enum Refused {
        StaleHandle,
        Mapped,
        NotMapped,
        QueueFull,
        OldEpoch,
        UnknownCommand,
    }

    struct Slot<B> {
        generation: u32,
        data: Option<B>,
        iova: Option<u64>,
    }

    /// Bound at submission: the region, its generation and the I/O address.
    struct Command {
        region: Region,
        iova: u64,
    }

    /// Per tag: a 4-bit counter placed in the CID's top bits, as Linux's NVMe
    /// driver does, and the outstanding command, if any.
    struct Queue {
        epoch: u32,
        tags: Vec<(u16, Option<Command>)>,
    }

    pub struct Runtime<B> {
        slots: Vec<Slot<B>>,
        queues: Vec<Queue>,
        free_iovas: Vec<u64>,
        next_iova: u64,
    }

    const TAG_BITS: u16 = 12;
    const TAG_MASK: u16 = (1 << TAG_BITS) - 1;

    impl<B: AsRef<[u8]>> Runtime<B> {
        pub fn new(queues: usize, depth: usize) -> Runtime<B> {
            assert!(depth <= TAG_MASK as usize + 1);
            let queue = |_| Queue { epoch: 0, tags: (0..depth).map(|_| (0, None)).collect() };
            Runtime {
                slots: Vec::new(),
                queues: (0..queues).map(queue).collect(),
                free_iovas: Vec::new(),
                next_iova: 0,
            }
        }

        pub fn create(&mut self, data: B) -> Region {
            let index = match self.slots.iter().position(|s| s.data.is_none()) {
                Some(index) => index,
                None => {
                    self.slots.push(Slot { generation: 0, data: None, iova: None });
                    self.slots.len() - 1
                }
            };
            self.slots[index].data = Some(data);
            Region { index, generation: self.slots[index].generation }
        }

        fn check(&self, r: Region) -> Result<usize, Refused> {
            match self.slots.get(r.index) {
                Some(s) if s.generation == r.generation => Ok(r.index),
                _ => Err(Refused::StaleHandle),
            }
        }

        pub fn read(&self, r: Region) -> Result<&[u8], Refused> {
            let i = self.check(r)?;
            self.slots[i].data.as_ref().map(|d| d.as_ref()).ok_or(Refused::StaleHandle)
        }

        /// Map the region for the device, on a fresh or released I/O address.
        pub fn map(&mut self, r: Region) -> Result<u64, Refused> {
            let i = self.check(r)?;
            if self.slots[i].iova.is_some() {
                return Err(Refused::Mapped);
            }
            let iova = match self.free_iovas.pop() {
                Some(iova) => iova,
                None => {
                    self.next_iova += 0x1000;
                    self.next_iova
                }
            };
            self.slots[i].iova = Some(iova);
            Ok(iova)
        }

        /// Legal while other commands for the region are outstanding.
        pub fn submit(&mut self, r: Region, queue: usize) -> Result<u16, Refused> {
            let i = self.check(r)?;
            let iova = self.slots[i].iova.ok_or(Refused::NotMapped)?;
            let tags = &mut self.queues[queue].tags;
            let tag = tags.iter().position(|t| t.1.is_none()).ok_or(Refused::QueueFull)?;
            tags[tag].1 = Some(Command { region: r, iova });
            Ok(tags[tag].0 << TAG_BITS | tag as u16)
        }

        /// Consume exactly one outstanding command, found by the key the device
        /// reported. Returns the region bound at submission, which may be stale.
        pub fn complete(&mut self, c: Completion) -> Result<Region, Refused> {
            let q = &mut self.queues[c.queue];
            if c.epoch != q.epoch {
                return Err(Refused::OldEpoch);
            }
            let entry = q.tags.get_mut((c.cid & TAG_MASK) as usize).ok_or(Refused::UnknownCommand)?;
            if entry.0 != c.cid >> TAG_BITS {
                return Err(Refused::UnknownCommand);
            }
            let command = entry.1.take().ok_or(Refused::UnknownCommand)?;
            entry.0 = (entry.0 + 1) & 0xf;
            self.release_if_unused(command.iova);
            Ok(command.region)
        }

        /// Stands for clearing the I/O page-table entry, INVALIDATE_IOMMU_PAGES
        /// and a finished COMPLETION_WAIT, with ATS disabled for the device
        /// (AMD IOMMU rev. 3.05, §2.4.1). The address stays out of use while
        /// an outstanding command still names it.
        pub fn unmap(&mut self, r: Region) -> Result<(), Refused> {
            let i = self.check(r)?;
            let iova = self.slots[i].iova.take().ok_or(Refused::NotMapped)?;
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

        /// Trusted reset evidence for one queue, such as a finished Delete I/O
        /// Submission Queue or CSTS.RDY = 0 (NVMe 2.3, §§5.3.4, 3.7.2). Retires
        /// every command on the queue and starts a new ring epoch.
        pub fn queue_reset(&mut self, queue: usize) -> usize {
            let q = &mut self.queues[queue];
            q.epoch += 1;
            let retired: Vec<u64> = q.tags.iter_mut().filter_map(|t| t.1.take()).map(|c| c.iova).collect();
            for &iova in &retired {
                self.release_if_unused(iova);
            }
            retired.len()
        }

        pub fn epoch(&self, queue: usize) -> u32 {
            self.queues[queue].epoch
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
}

use runtime::{Completion, Refused, Runtime};

fn done(queue: usize, epoch: u32, cid: u16) -> Completion {
    Completion { queue, epoch, cid }
}

fn main() {
    let mut rt = Runtime::new(2, 4);

    // Children before reclamation. New submissions stay legal while others
    // are outstanding, and the frame stays while the device can reach it.
    let a = rt.create(vec![42]);
    assert_eq!(rt.submit(a, 0), Err(Refused::NotMapped));
    rt.map(a).unwrap();
    let first = rt.submit(a, 0).unwrap();
    let second = rt.submit(a, 0).unwrap();
    std::mem::forget(a); // handles are Copy: forgetting one frees nothing
    assert_eq!(rt.discard(a), Err(Refused::Mapped));
    assert_eq!(rt.read(a), Ok(&[42][..]));
    println!("ok: discard refused with two commands outstanding");

    // Out-of-order and duplicate completions, before and after tag reuse.
    assert_eq!(rt.complete(done(0, 0, second)), Ok(a));
    assert_eq!(rt.complete(done(0, 0, second)), Err(Refused::UnknownCommand));
    let third = rt.submit(a, 0).unwrap();
    assert_eq!(third & 0xfff, second & 0xfff);
    assert_eq!(rt.complete(done(0, 0, second)), Err(Refused::UnknownCommand));
    assert_eq!(rt.outstanding(a), 2);
    assert_eq!(rt.complete(done(0, 0, first)), Ok(a));
    assert_eq!(rt.complete(done(0, 0, third)), Ok(a));
    rt.unmap(a).unwrap();
    rt.discard(a).unwrap();
    assert_eq!(rt.read(a), Err(Refused::StaleHandle));
    println!("ok: duplicate and out-of-order completions");

    // The old wrong_region: a completion retires the command bound at
    // submission, whichever region the caller had in mind.
    let b = rt.create(vec![1]); // a's slot, next generation
    assert_eq!(rt.read(a), Err(Refused::StaleHandle));
    let c = rt.create(vec![2]);
    rt.map(b).unwrap();
    let c_iova = rt.map(c).unwrap();
    let from_b = rt.submit(b, 1).unwrap();
    let from_c = rt.submit(c, 1).unwrap();
    assert_eq!(rt.complete(done(1, 0, from_b)), Ok(b));
    assert_eq!(rt.complete(done(1, 0, 0x0fff)), Err(Refused::UnknownCommand));
    assert_eq!(rt.outstanding(c), 1);
    println!("ok: completion goes to the region bound at submission");

    // Driver failure with c's completion lost: invalidate the mapping, release
    // the frame, and keep its I/O address out of use until the queue resets.
    rt.unmap(c).unwrap();
    rt.discard(c).unwrap();
    assert_eq!(rt.outstanding(c), 1);
    assert_eq!(rt.quarantined(), vec![c_iova]);
    let d = rt.create(vec![3]);
    assert_ne!(rt.map(d).unwrap(), c_iova);
    assert_eq!(rt.queue_reset(1), 1);
    assert!(rt.quarantined().is_empty());
    println!("ok: frame released after invalidation, address held until reset");

    // A completion read from the old ring names a key that the new epoch
    // has reused. The epoch refuses it.
    let _ = rt.submit(d, 1).unwrap();
    let reused = rt.submit(d, 1).unwrap();
    assert_eq!(reused, from_c);
    assert_eq!(rt.complete(done(1, 0, from_c)), Err(Refused::OldEpoch));
    assert_eq!(rt.complete(done(1, rt.epoch(1), reused)), Ok(d));
    println!("ok: post-reset completion refused");

    // Expected compile error E0616: the runtime's fields are private.
    #[cfg(client_frees)]
    let _ = rt.slots.clear();

    // Expected compile error E0451: a handle cannot be forged.
    #[cfg(forge_handle)]
    let _ = runtime::Region { index: 0, generation: 0 };

    // Compiles and runs: a driver that reads the completion ring itself can
    // report a command the device has not finished. The frame stays protected,
    // but the key and the quarantined address become reusable.
    #[cfg(forged_completion)]
    {
        let f = rt.create(vec![9]);
        let iova = rt.map(f).unwrap();
        let cid = rt.submit(f, 0).unwrap();
        rt.unmap(f).unwrap();
        rt.discard(f).unwrap();
        let _ = rt.complete(done(0, rt.epoch(0), cid));
        let g = rt.create(vec![10]);
        assert_eq!(rt.map(g).unwrap(), iova);
        println!("forged completion accepted: address reused");
    }
}

// The six gaps, one test each. Build with `rustc --test`. On this unfixed copy
// every test is expected to fail; `gap6` fails to compile, because the unfixed
// API has no way to return an outstanding write's bytes.
#[cfg(test)]
mod gaps {
    use super::done;
    use super::runtime::Runtime;
    use std::cell::Cell;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::rc::Rc;

    /// A buffer that counts its drops, so a test sees when the runtime frees it.
    struct Probe {
        bytes: Vec<u8>,
        drops: Rc<Cell<usize>>,
    }

    impl AsRef<[u8]> for Probe {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    /// Gap 1. Queue 1 shares its completion ring with queue 0. A completion it
    /// posted before Delete I/O Submission Queue finished is still unread.
    #[test]
    fn gap1_deleted_queue_completion_in_shared_ring() {
        let mut rt = Runtime::new(2, 4);
        let r = rt.create(vec![1]);
        rt.map(r).unwrap();
        let old = rt.submit(r, 1).unwrap();
        // The device posts old's completion, then the delete of queue 1 finishes.
        rt.queue_reset(1);
        let s = rt.create(vec![2]);
        rt.map(s).unwrap();
        let new = rt.submit(s, 1).unwrap();
        assert_eq!(new, old, "the re-created queue reuses the key");
        // The runtime now reads old's completion. The shared ring was neither
        // drained nor replaced, so its current epoch is the only one to give.
        let stale = rt.complete(done(1, rt.epoch(1), old));
        assert_ne!(stale, Ok(s), "a completion left in the shared ring retired the command that reused its key");
    }

    /// Gap 2. Queue 1 does not exist; every entry point must refuse it.
    #[test]
    fn gap2_unknown_queue_refused() {
        let mut rt = Runtime::new(1, 4);
        let r = rt.create(vec![1]);
        rt.map(r).unwrap();
        let mut panicked = Vec::new();
        if catch_unwind(AssertUnwindSafe(|| { let _ = rt.submit(r, 1); })).is_err() {
            panicked.push("submit");
        }
        if catch_unwind(AssertUnwindSafe(|| { let _ = rt.complete(done(1, 0, 0)); })).is_err() {
            panicked.push("complete");
        }
        if catch_unwind(AssertUnwindSafe(|| { let _ = rt.queue_reset(1); })).is_err() {
            panicked.push("queue_reset");
        }
        if catch_unwind(AssertUnwindSafe(|| { let _ = rt.epoch(1); })).is_err() {
            panicked.push("epoch");
        }
        assert!(panicked.is_empty(), "queue 1 of 1 panicked instead of being refused in {:?}", panicked);
    }

    /// Gap 3. A handle works only in the runtime that issued it.
    #[test]
    fn gap3_handle_bound_to_its_runtime() {
        let mut one = Runtime::new(1, 4);
        let mut two = Runtime::new(1, 4);
        let a = one.create(vec![1]);
        let b = two.create(vec![2]);
        let read = two.read(a).is_ok();
        let discarded = two.discard(a).is_ok();
        let b_freed = two.read(b).is_err();
        assert!(
            !read && !discarded,
            "runtime two accepted runtime one's handle: read {}, discard {}, own region b freed {}",
            read, discarded, b_freed
        );
    }

    /// Gap 4. The run ends with a region mapped and a command outstanding.
    #[test]
    fn gap4_run_end_never_frees_a_mapped_buffer() {
        let drops = Rc::new(Cell::new(0));
        {
            let mut rt = Runtime::new(1, 4);
            let r = rt.create(Probe { bytes: vec![1], drops: drops.clone() });
            rt.map(r).unwrap();
            rt.submit(r, 0).unwrap();
        }
        assert_eq!(drops.get(), 0, "ending the run freed a buffer the device can still reach");
    }

    /// Gap 5. A two-frame buffer must not share I/O addresses with the next region.
    #[test]
    fn gap5_mapped_ranges_do_not_overlap() {
        let mut rt = Runtime::new(1, 4);
        let a = rt.create(vec![0; 0x2000]);
        let b = rt.create(vec![1]);
        let ia = rt.map(a);
        let ib = rt.map(b).unwrap();
        if let Ok(ia) = ia {
            let end = ia + 0x2000;
            assert!(
                ib >= end || ib + 0x1000 <= ia,
                "region a spans {:#x}..{:#x}, which overlaps region b at {:#x}",
                ia, end, ib
            );
        }
    }

    /// Gap 6. A write's completion is lost and its frame released. The reset
    /// that retires it must hand back its bytes, so the write can be replayed.
    #[cfg(gap6)]
    #[test]
    fn gap6_outstanding_write_keeps_its_payload() {
        let mut rt = Runtime::new(1, 4);
        let w = rt.create(vec![5, 6, 7]);
        rt.map(w).unwrap();
        rt.submit(w, 0).unwrap();
        rt.unmap(w).unwrap();
        rt.discard(w).unwrap();
        let lost = rt.queue_reset(0);
        assert_eq!(lost[0].payload, Some(vec![5, 6, 7]));
    }
}
