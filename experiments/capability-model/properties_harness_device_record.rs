//! The harness's device command record (mod device_record of properties_harness.rs).

use super::{Command, GCap, Harness, Op, Property, Rights, State, FRAME, GENERATIONS, TAG_MASK};
use super::super::caps::{Done, Lost, Refused};

impl<'a> Harness<'a> {
    pub(super) fn submitted(&mut self, s: usize, d: Option<usize>, m: Option<GCap>, queue: usize, op: Op, cid: u16) {
        let (d, m, iova) = match (d, m) {
            (Some(d), Some(m)) => match m.mapped {
                Some((md, iova)) if md == d => (d, m, iova),
                _ => return self.fail(Property::Confinement, format!("subject {} submitted to device {} through a mapping outside its domain", s, d)),
            },
            _ => return self.fail(Property::Confinement, format!("subject {} submitted without a device capability and a mapping", s)),
        };
        // The CID must name a free tag of a live, configured queue, with
        // the generation that the tag's completions give.
        let dev = &self.devices[d];
        if queue >= dev.queue_rings.len() || dev.deleted[queue] {
            return self.fail(Property::Completion, format!("subject {} submitted to queue {} of device {}, which has no such live queue", s, queue, d));
        }
        let tag = (cid & TAG_MASK) as usize;
        let completions = match dev.completions[queue].get(tag) {
            Some(&n) => n,
            None => return self.fail(Property::Completion, format!("a command on device {} queue {} got CID {:#x}, whose tag is past the queue's depth", d, queue, cid)),
        };
        if let Some(c) = self.commands.iter().find(|c| c.device == d && c.queue == queue && (c.cid & TAG_MASK) as usize == tag && c.active()) {
            return self.fail(Property::Completion, format!("a command on device {} queue {} got CID {:#x}, but {:?} command {:#x} holds its tag", d, queue, cid, c.state, c.cid));
        }
        let generation = (completions % GENERATIONS) as u16;
        if cid >> 12 != generation {
            return self.fail(Property::Completion, format!("a command on device {} queue {} got CID {:#x}, but its tag's generation is {}", d, queue, cid, generation));
        }
        let frame = m.object;
        if let Some(prev) = self.commands.iter().rev().find(|c| c.device == d && c.queue == queue && c.cid == cid) {
            let between = completions - prev.completions_before;
            match prev.state {
                // A completion retired the earlier command, or the tag
                // completed other commands since reset evidence stopped
                // it: the generation wrapped.
                State::Retired | State::Stopped if between >= GENERATIONS => {
                    self.stats.wrap_reuses += 1;
                    let (old, new) = (self.objects[prev.frame].parent, self.objects[frame].parent);
                    if old != new {
                        self.stats.wrap_reuses_other_object += 1;
                    }
                    if let (Some(old), Some(new)) = (old, new) {
                        if self.objects[old].disjoint(&self.objects[new]) {
                            self.stats.wrap_reuses_disjoint += 1;
                        }
                    }
                }
                // Reset evidence stopped it and nothing completed since.
                State::Stopped if between == 0 => self.stats.reuses_after_reset_evidence += 1,
                state => {
                    let what = format!("CID {:#x} on device {} queue {} came back after {} completions on its tag, from a {:?} command", cid, d, queue, between, state);
                    return self.fail(Property::Completion, what);
                }
            }
        }
        let payload = match op {
            Op::Write => {
                let at = self.at(self.objects[frame].base);
                Some(self.memory[at..at + FRAME].to_vec())
            }
            Op::Read => None,
        };
        self.commands.push(Command { device: d, queue, cid, iova, op, frame, mapping: m.id, payload, state: State::Working, submitter: s, completions_before: completions });
    }

    /// The device does part of a command's work through the command's own
    /// I/O address. The record allows it only while the command's mapping
    /// is live, and a write into the frame only if that mapping has Write.
    pub(super) fn access(&mut self, command: usize, offset: usize, bytes: Vec<u8>) -> (bool, String) {
        let c = &self.commands[command];
        let (d, iova, op, mapping, frame) = (c.device, c.iova, c.op, c.mapping, c.frame);
        let live = self.caps().find(|m| m.id == mapping && m.mapped == Some((d, iova))).map(|m| m.rights);
        let at = self.at(self.objects[frame].base) + offset;
        let len = bytes.len();
        let (ok, answer, allowed) = match op {
            // The device reads from storage and writes the frame.
            Op::Read => {
                let result = self.model.dma_write(d, iova, offset, &bytes);
                let allowed = live.map_or(false, |r| r.contains(Rights::WRITE));
                if result.is_ok() && allowed {
                    self.memory[at..at + len].copy_from_slice(&bytes);
                }
                (result.is_ok(), format!("{:?}", result), allowed)
            }
            // The device reads the frame and writes to storage.
            Op::Write => {
                let result = self.model.dma_read(d, iova, offset, len);
                let allowed = live.is_some();
                if let (Ok(read), true) = (&result, allowed) {
                    if read[..] != self.memory[at..at + len] {
                        self.fail(Property::Integrity, format!("device {} read bytes at I/O address {:#x} that the record does not hold", d, iova));
                    }
                }
                (result.is_ok(), format!("{:?}", result.map(|b| b.len())), allowed)
            }
        };
        if ok && !allowed {
            // Reused: another live mapping now holds the command's address.
            let reused = self.caps().any(|m| m.mapped == Some((d, iova)) && m.id != mapping);
            let property = if reused { Property::AddressReuse } else { Property::Integrity };
            let what = format!(
                "device {} reached memory through I/O address {:#x} for command {:#x} on queue {}, whose mapping {}",
                d,
                iova,
                self.commands[command].cid,
                self.commands[command].queue,
                if reused { "was removed and whose address now maps another frame" } else if live.is_some() { "is read-only" } else { "was removed" }
            );
            self.fail(property, what);
        } else if !ok && allowed {
            self.stats.allowed_accesses_refused += 1;
        }
        (ok, answer)
    }

    pub(super) fn reaped(&mut self, d: usize, ring: usize, results: &[Result<Done, Refused>]) {
        let entries = match self.devices[d].rings.iter_mut().find(|r| r.0 == ring) {
            Some(r) => std::mem::take(&mut r.1),
            None => return self.fail(Property::Completion, format!("ring {} of device {} was read, but the device has no such ring", ring, d)),
        };
        if results.len() != entries.len() {
            return self.fail(Property::Completion, format!("ring {} of device {} held {} entries in the record, but reading it gave {} results", ring, d, entries.len(), results.len()));
        }
        for (entry, result) in entries.iter().zip(results) {
            let command = entry.command;
            match result {
                Ok(done) => {
                    if (done.queue, done.cid) != (entry.queue, entry.cid) {
                        return self.fail(
                            Property::Completion,
                            format!("the entry for queue {} CID {:#x} retired queue {} CID {:#x}", entry.queue, entry.cid, done.queue, done.cid),
                        );
                    }
                    let state = self.commands[command].state;
                    if state != State::Posted {
                        let c = &self.commands[command];
                        let held = self.mapping_live(d, c.iova) || self.model.quarantined(d).map_or(false, |q| q.contains(&c.iova));
                        let what = format!(
                            "a completion for queue {} CID {:#x} retired a command the device {}{}",
                            entry.queue,
                            entry.cid,
                            match state {
                                State::Working => "has not finished",
                                State::Retired => "had finished and that was already retired",
                                _ => "stopped on reset evidence",
                            },
                            if state == State::Working && !held {
                                format!("; its I/O address {:#x} is released while the device may still use it", c.iova)
                            } else {
                                String::new()
                            }
                        );
                        return self.fail(Property::Completion, what);
                    }
                    self.commands[command].state = State::Retired;
                    self.stats.retired += 1;
                    let tag = (entry.cid & TAG_MASK) as usize;
                    if let Some(n) = self.devices[d].completions.get_mut(entry.queue).and_then(|q| q.get_mut(tag)) {
                        *n += 1;
                    }
                }
                Err(_) => {
                    if self.commands[command].state == State::Posted {
                        return self.fail(Property::Completion, format!("the device's completion for queue {} CID {:#x} retired nothing", entry.queue, entry.cid));
                    }
                }
            }
        }
    }

    /// Reset evidence: `lost` must be exactly the commands the device was
    /// working on or had finished without the kernel reading the
    /// completion, on one queue or on the whole device.
    pub(super) fn lost(&mut self, s: usize, d: usize, queue: Option<usize>, lost: &[Lost]) {
        let expected: Vec<usize> = (0..self.commands.len())
            .filter(|&i| {
                let c = &self.commands[i];
                c.device == d && c.active() && queue.map_or(true, |q| c.queue == q)
            })
            .collect();
        let mut want: Vec<(usize, u16)> = expected.iter().map(|&i| (self.commands[i].queue, self.commands[i].cid)).collect();
        let mut got: Vec<(usize, u16)> = lost.iter().map(|l| (l.queue, l.cid)).collect();
        want.sort();
        got.sort();
        if want != got {
            return self.fail(Property::ResetEvidence, format!("reset evidence on device {} returned {:x?}, but the device had {:x?} outstanding", d, got, want));
        }
        for l in lost {
            let i = match expected.iter().copied().find(|&i| (self.commands[i].queue, self.commands[i].cid) == (l.queue, l.cid)) {
                Some(i) => i,
                None => continue,
            };
            let c = &self.commands[i];
            if l.op != c.op || l.payload != c.payload {
                return self.fail(Property::ResetEvidence, format!("lost command {:#x} on queue {} came back without the bytes it was submitted with", l.cid, l.queue));
            }
            if c.op == Op::Write {
                self.stats.lost_writes += 1;
                let reader = self.caps_of(s).any(|g| g.object == c.frame && g.rights.contains(Rights::READ));
                if s != c.submitter && !reader {
                    self.stats.payloads_to_non_readers += 1;
                    if self.stats.first_payload_to_non_reader.is_none() {
                        self.stats.first_payload_to_non_reader = Some((self.seed, self.step));
                    }
                }
            }
        }
        for i in expected {
            self.commands[i].state = State::Stopped;
        }
    }

    fn caps_of(&self, s: usize) -> impl Iterator<Item = &GCap> + '_ {
        self.slots[s].iter().flatten()
    }
}
