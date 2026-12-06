//! Tests for rules 1 to 11 (mod rules included by devices.rs).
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
