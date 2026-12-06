//! Tests for device rules (mod device_rules included by devices.rs).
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
