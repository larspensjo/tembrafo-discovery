//! The harness's model-step application (mod apply of properties_harness.rs).

use super::{Entry, FRAME, GCap, GObject, Harness, Kind, Property, Rights, State, Step, ROOT_BASE};
use super::super::caps::Mapping;

impl<'a> Harness<'a> {
    // Applying a step to the model and the record.
    pub(super) fn apply(&mut self, step: &Step) -> (bool, String) {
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
}
