// Capability model (R06, I06, I15), item 2 of the capability-layer step.
// Subjects hold capabilities in numbered slots. A capability names an object
// with rights, and is derived from another capability or retyped from
// untyped memory. Revoking a capability deletes everything derived from it.
// Most rules follow the seL4 17.0.0 source, frame rights its x86 version.
// Rule 9's receiver check and rule 11 are the model's own; the README's
// table says which is which (README.md#item-2-the-capability-model).
// No unsafe code.
//
// Each rule has one or more mutants: building with `--cfg break_<name>` undoes
// that rule, or one part of it, alone, so that its test can be shown failing.
// The README lists them.
mod caps {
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
    }

    impl Kind {
        fn bits(self) -> u32 {
            match self {
                Kind::Untyped { bits } => bits,
                Kind::Frame => FRAME_BITS,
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
    }

    /// What a subject can learn about a capability in one of its slots.
    #[derive(Debug, PartialEq, Eq)]
    pub struct View {
        pub kind: Kind,
        pub base: usize,
        pub rights: Rights,
        pub badge: u64,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Object {
        id: u64,
        kind: Kind,
        base: usize,
    }

    /// A capability and its place in the derivation tree. `watermark` is
    /// used only by untyped capabilities: the bytes of the region, counted
    /// from its start, that allocation has passed.
    #[derive(Clone, Debug)]
    struct Cap {
        id: u64,
        parent: Option<u64>,
        object: Object,
        rights: Rights,
        badge: u64,
        watermark: usize,
    }

    /// The kernel's state. An object exists while any capability names it,
    /// so deleting the last capability to an object destroys it. Its bytes
    /// stay in memory until its untyped region is reset.
    ///
    /// Every operation takes the acting subject's number from its caller
    /// and trusts it. The private fields stop a caller from building or
    /// altering a capability, but not from acting as another subject: the
    /// harness that calls the model chooses the actor, as seL4 knows which
    /// thread made a system call.
    pub struct Space {
        memory: Vec<u8>,
        cspaces: Vec<Vec<Option<Cap>>>,
        next_id: u64,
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
            let mut space = Space { memory: vec![STALE; 1 << ROOT_BITS], cspaces: vec![vec![None; slots]; subjects], next_id: 0 };
            let root = space.object(Kind::Untyped { bits: ROOT_BITS }, ROOT_BASE);
            let id = space.id();
            space.cspaces[0][0] = Some(Cap { id, parent: None, object: root, rights: Rights::ALL, badge: 0, watermark: 1 << ROOT_BITS });
            for k in 1..subjects {
                let inbox = space.object(Kind::Endpoint, INBOX_BASE + (k << ENDPOINT_BITS));
                let send = space.id();
                space.cspaces[0][k] = Some(Cap { id: send, parent: None, object: inbox, rights: Rights::ALL, badge: 0, watermark: 0 });
                let id = space.id();
                space.cspaces[k][0] = Some(Cap { id, parent: Some(send), object: inbox, rights: Rights::READ, badge: 0, watermark: 0 });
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
            Ok(View { kind: cap.object.kind, base: cap.object.base, rights: cap.rights, badge: cap.badge })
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
            if let Kind::Untyped { bits } = kind {
                if bits < MIN_UNTYPED_BITS {
                    return Err(Refused::InvalidSize);
                }
            }
            let bits = kind.bits();
            // Mutant break_reset_children: reset even while children exist.
            let reset = cfg!(break_reset_children) || !self.has_children(cap.id);
            #[cfg(not(break_watermark))]
            let free = if reset { 0 } else { cap.watermark };
            // Mutant break_watermark: reuse the lowest freed space, unzeroed.
            #[cfg(break_watermark)]
            let free = if reset { 0 } else { self.lowest_gap(&cap, bits) };
            if bits > region_bits || (1usize << region_bits) - free < 1 << bits {
                return Err(Refused::NotEnoughMemory);
            }
            let slot = self.free_slot(s)?;
            // Mutant break_reset_zero: reset without zeroing.
            if reset && !cfg!(break_reset_zero) {
                let at = cap.object.base - ROOT_BASE;
                self.memory[at..at + cap.watermark].fill(0);
            }
            // Mutant break_align: allocate at the watermark, unaligned.
            let start = if cfg!(break_align) { cap.object.base + free } else { align_up(cap.object.base + free, bits) };
            let watermark = start + (1 << bits) - cap.object.base;
            #[cfg(break_watermark)]
            let watermark = if reset { watermark } else { watermark.max(cap.watermark) };
            self.cap_mut(s, untyped)?.watermark = watermark;
            let object = self.object(kind, start);
            let id = self.id();
            self.cspaces[s][slot] = Some(Cap { id, parent: Some(cap.id), object, rights: Rights::ALL, badge: 0, watermark: 0 });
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
                Kind::Untyped { .. } => {
                    // Mutant break_revoke_first: copy it anyway.
                    if self.has_children(source.id) && !cfg!(break_revoke_first) {
                        return Err(Refused::RevokeFirst);
                    }
                    // Mutant break_copy_watermark: the copy starts at the
                    // region's start, forgetting the bytes the source used.
                    if cfg!(break_copy_watermark) {
                        cap.watermark = 0;
                    }
                }
                // Requested rights above the source's are silently dropped
                // (objecttype.c, maskCapRights). An x86 frame has no
                // write-only form: without Read, a frame capability is
                // kernel-only and can neither read nor write (x86 vspace.c,
                // maskVMRights).
                // Mutant break_rights: keep the requested rights.
                // Mutant break_write_only: a frame keeps Write without Read.
                _ => {
                    let mut kept = if cfg!(break_rights) { rights } else { source.rights & rights };
                    if source.object.kind == Kind::Frame && !kept.contains(Rights::READ) && !cfg!(break_write_only) {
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
                // Mutant break_badge: replace it.
                if source.badge != 0 && !cfg!(break_badge) {
                    return Err(Refused::BadgeSet);
                }
                cap.badge = badge;
            }
            // The source of an untyped copy is marked full, so that it cannot
            // allocate in the region that the copy now allocates from
            // (cnode.c, setUntypedCapAsFull). The copy keeps the watermark.
            // Mutant break_untyped_full: leave the source's watermark alone.
            if let Kind::Untyped { bits } = source.object.kind {
                if !cfg!(break_untyped_full) {
                    self.cap_mut(s, src)?.watermark = 1 << bits;
                }
            }
            // Mutant break_copy_child: as in seL4, a copy made from a plain
            // copy goes beside its source, under the source's parent, so
            // revoking the source cannot reach it (cnode.c, isMDBParentOf).
            #[cfg(break_copy_child)]
            if self.is_plain_copy(&source) {
                cap.parent = source.parent;
            }
            cap.id = self.id();
            Ok(cap)
        }

        /// For mutant break_copy_child: whether a capability is a plain
        /// copy, one that seL4 would not mark revocable. It names the same
        /// object as its parent with the same badge and is not untyped.
        #[cfg(break_copy_child)]
        fn is_plain_copy(&self, cap: &Cap) -> bool {
            !matches!(cap.object.kind, Kind::Untyped { .. })
                && self.caps().any(|p| Some(p.id) == cap.parent && p.object.id == cap.object.id && p.badge == cap.badge)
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
            // Mutant break_grant: Write alone suffices.
            // Mutant break_send_write: Grant alone suffices.
            let needed = if cfg!(break_grant) {
                Rights::WRITE
            } else if cfg!(break_send_write) {
                Rights::GRANT
            } else {
                Rights::WRITE | Rights::GRANT
            };
            if !ep.rights.contains(needed) {
                return Err(Refused::NoRight);
            }
            let endpoint = ep.object.id;
            let cspace = self.cspaces.get(to).ok_or(Refused::NoSlot)?;
            // Mutant break_receiver_read: any capability to the endpoint will do.
            let receives = cspace
                .iter()
                .flatten()
                .any(|cap| cap.object.id == endpoint && (cfg!(break_receiver_read) || cap.rights.contains(Rights::READ)));
            // Mutant break_receiver: deliver to any subject.
            if !receives && !cfg!(break_receiver) {
                return Err(Refused::NotReceiver);
            }
            self.cap(s, src)?;
            let slot = self.free_slot(to)?;
            let mut cap = self.derived(s, src, Rights::ALL, None)?;
            // Mutant break_transfer_rights: delivery hands over all rights.
            if cfg!(break_transfer_rights) {
                cap.rights = Rights::ALL;
            }
            self.cspaces[to][slot] = Some(cap);
            Ok(slot)
        }

        /// Delete one capability. Its children stay in the derivation tree
        /// under its parent, as seL4 unlinks only the deleted entry from its
        /// derivation list (cnode.c, emptySlot).
        pub fn delete(&mut self, s: usize, slot: usize) -> Result<(), Refused> {
            let cap = self.cap(s, slot)?.clone();
            self.cspaces[s][slot] = None;
            for child in self.cspaces.iter_mut().flatten().flatten() {
                if child.parent == Some(cap.id) {
                    // Mutant break_reparent: the children leave the tree.
                    child.parent = if cfg!(break_reparent) { None } else { cap.parent };
                }
            }
            Ok(())
        }

        /// Delete every capability derived from the one in `slot`, at any
        /// depth and in any subject's slots, but not that capability itself
        /// (cnode.c, cteRevoke).
        pub fn revoke(&mut self, s: usize, slot: usize) -> Result<(), Refused> {
            let id = self.cap(s, slot)?.id;
            // Mutant break_revoke: delete only the direct children, whose own
            // children then move up under the revoked capability.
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
            for entry in self.cspaces.iter_mut().flatten() {
                if entry.as_ref().map_or(false, |cap| cap.id != id && doomed.contains(&cap.id)) {
                    *entry = None;
                }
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
                // Mutant break_bounds: skip the frame's bounds.
                Some(end) if end <= 1 << FRAME_BITS || cfg!(break_bounds) => Ok(cap.object.base - ROOT_BASE + offset),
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
    }
}

use caps::{Kind, Refused, Rights, Space};

fn main() {
    // Subject 0 holds the root untyped region; subject 1 holds its inbox.
    let mut s = Space::boot(2, 8);

    // The root region boots full of stale bytes. The first retype resets
    // and zeroes it, so a new frame reads zero.
    let u = s.retype(0, 0, Kind::Untyped { bits: 13 }).unwrap();
    let f = s.retype(0, u, Kind::Frame).unwrap();
    assert_eq!(s.inspect(0, f).map(|v| (v.kind, v.base)), Ok((Kind::Frame, 0x10_0000)));
    assert_eq!(s.read(0, f, 0, 2), Ok(vec![0, 0]));
    s.write(0, f, 0, &[1, 2]).unwrap();
    println!("ok: the first retype reset the root region");

    // Subject 0 derives a read-only copy and sends it to subject 1 over its
    // inbox. The copy arrives with its rights unchanged.
    let ro = s.derive(0, f, Rights::READ, None).unwrap();
    let given = s.transfer(0, 1, ro, 1).unwrap();
    assert_eq!(s.inspect(1, given).map(|v| v.rights), Ok(Rights::READ));
    assert_eq!(s.write(1, given, 0, &[9]), Err(Refused::NoRight));
    assert_eq!(s.read(1, given, 0, 2), Ok(vec![1, 2]));
    println!("ok: subject 1 reads through a read-only copy");

    // A badge is set once.
    let ep = s.retype(0, 0, Kind::Endpoint).unwrap();
    let badged = s.derive(0, ep, Rights::ALL, Some(7)).unwrap();
    assert_eq!(s.inspect(0, badged).map(|v| v.badge), Ok(7));
    assert_eq!(s.derive(0, badged, Rights::ALL, Some(8)), Err(Refused::BadgeSet));
    println!("ok: a badge cannot be changed");

    // While f lives, the 8 KiB region allocates only past its watermark.
    let g = s.retype(0, u, Kind::Frame).unwrap();
    assert_eq!(s.inspect(0, g).map(|v| v.base), Ok(0x10_1000));
    assert_eq!(s.retype(0, u, Kind::Frame), Err(Refused::NotEnoughMemory));
    println!("ok: the region is full while its children live");

    // Revoking the untyped deletes both frames and subject 1's copy. The
    // next retype resets the region and zeroes the old bytes.
    s.revoke(0, u).unwrap();
    assert_eq!(s.inspect(1, given), Err(Refused::EmptySlot));
    let h = s.retype(0, u, Kind::Frame).unwrap();
    assert_eq!(s.inspect(0, h).map(|v| v.base), Ok(0x10_0000));
    assert_eq!(s.read(0, h, 0, 2), Ok(vec![0, 0]));
    println!("ok: revoke reached subject 1, and the region reset to zero");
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
