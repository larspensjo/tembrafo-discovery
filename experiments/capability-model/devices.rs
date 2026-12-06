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
#[path = "devices_caps.rs"]
mod caps;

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
#[path = "devices_rules.rs"]
mod rules;

// One test per device rule, numbered after item 2's. Each test exercises
// only its own rule's failure, so that each mutant fails its own test
// alone. Device 0's capability is in subject 0's slot `subjects`.
#[cfg(test)]
#[path = "devices_device_rules.rs"]
mod device_rules;
