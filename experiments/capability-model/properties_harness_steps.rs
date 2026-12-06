//! The harness's operation types and generator (mod steps of properties_harness.rs).

use super::{FRAME, GCap, GObject, Harness, Kind, Op, Rights, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Retype,
    Derive,
    Transfer,
    Delete,
    Revoke,
    Write,
    Read,
    Map,
    Submit,
    Access,
    Finish,
    Forge,
    Reap,
    DeleteQueue,
    Recreate,
    Reset,
}

/// Relative weights of the operations. The driver writes a ring
/// (`Forge`) only in the forged_completion build.
pub(super) const WEIGHTS: [(Choice, u32); 16] = [
    (Choice::Retype, 10),
    (Choice::Derive, 7),
    (Choice::Transfer, 6),
    (Choice::Delete, 6),
    (Choice::Revoke, 3),
    (Choice::Write, 6),
    (Choice::Read, 3),
    (Choice::Map, 9),
    (Choice::Submit, 14),
    (Choice::Access, 8),
    (Choice::Finish, 12),
    (Choice::Forge, if cfg!(forged_completion) { 4 } else { 0 }),
    (Choice::Reap, 9),
    (Choice::DeleteQueue, 2),
    (Choice::Recreate, 3),
    (Choice::Reset, 1),
];

#[derive(Clone, Debug)]
pub(super) enum Step {
    Retype { s: usize, untyped: usize, kind: Kind },
    Derive { s: usize, src: usize, rights: Rights, badge: Option<u64> },
    Transfer { s: usize, endpoint: usize, src: usize, to: usize },
    Delete { s: usize, slot: usize },
    Revoke { s: usize, slot: usize },
    Write { s: usize, slot: usize, offset: usize, bytes: Vec<u8> },
    Read { s: usize, slot: usize, offset: usize, len: usize },
    Map { s: usize, device: usize, frame: usize },
    Submit { s: usize, device: usize, mapping: usize, queue: usize, op: Op },
    /// The device does part of a command's work: for a read it writes
    /// `bytes` into the frame, for a write it reads `bytes.len()` bytes.
    Access { command: usize, offset: usize, bytes: Vec<u8> },
    /// The device finishes a command and posts its completion.
    Finish { command: usize },
    /// The driver posts a completion for a command the device has not
    /// finished (forged_completion build only).
    Forge { command: usize },
    Reap { d: usize, ring: usize },
    DeleteQueue { s: usize, device: usize, queue: usize },
    Recreate { s: usize, device: usize, queue: usize },
    Reset { s: usize, device: usize },
}

impl Step {
    pub(super) fn choice(&self) -> Choice {
        match self {
            Step::Retype { .. } => Choice::Retype,
            Step::Derive { .. } => Choice::Derive,
            Step::Transfer { .. } => Choice::Transfer,
            Step::Delete { .. } => Choice::Delete,
            Step::Revoke { .. } => Choice::Revoke,
            Step::Write { .. } => Choice::Write,
            Step::Read { .. } => Choice::Read,
            Step::Map { .. } => Choice::Map,
            Step::Submit { .. } => Choice::Submit,
            Step::Access { .. } => Choice::Access,
            Step::Finish { .. } => Choice::Finish,
            Step::Forge { .. } => Choice::Forge,
            Step::Reap { .. } => Choice::Reap,
            Step::DeleteQueue { .. } => Choice::DeleteQueue,
            Step::Recreate { .. } => Choice::Recreate,
            Step::Reset { .. } => Choice::Reset,
        }
    }

    pub(super) fn describe(&self) -> String {
        match self {
            Step::Write { s, slot, offset, bytes } => format!("Write {{ s: {}, slot: {}, offset: {:#x}, len: {} }}", s, slot, offset, bytes.len()),
            Step::Read { s, slot, offset, len } => format!("Read {{ s: {}, slot: {}, offset: {:#x}, len: {} }}", s, slot, offset, len),
            Step::Access { command, offset, bytes } => format!("Access {{ command: {}, offset: {:#x}, len: {} }}", command, offset, bytes.len()),
            other => format!("{:?}", other),
        }
    }
}

/// A test on a capability and its object, for choosing slots.
type Want = fn(&GCap, &GObject) -> bool;

impl<'a> Harness<'a> {
    // Choosing operations.

    fn slots_where(&self, s: usize, want: impl Fn(&GCap, &GObject) -> bool) -> Vec<usize> {
        (0..self.config.slots).filter(|&i| self.slots[s][i].as_ref().map_or(false, |c| want(c, &self.objects[c.object]))).collect()
    }

    /// A slot holding a wanted capability, or now and then any slot
    /// number, including one past the end.
    fn pick_slot(&mut self, s: usize, want: impl Fn(&GCap, &GObject) -> bool) -> usize {
        let candidates = self.slots_where(s, want);
        if candidates.is_empty() || self.rng.chance(5) {
            self.rng.below(self.config.slots + 1)
        } else {
            candidates[self.rng.below(candidates.len())]
        }
    }

    /// Usually a subject that holds every kind of capability the
    /// operation needs; now and then any subject.
    fn actor(&mut self, needs: &[Want]) -> usize {
        let able: Vec<usize> = (0..self.config.subjects).filter(|&s| needs.iter().all(|&want| !self.slots_where(s, want).is_empty())).collect();
        if able.is_empty() || self.rng.chance(10) {
            self.rng.below(self.config.subjects)
        } else {
            able[self.rng.below(able.len())]
        }
    }

    fn working(&self) -> Vec<usize> {
        (0..self.commands.len()).filter(|&i| self.commands[i].state == State::Working).collect()
    }

    pub(super) fn generate(&mut self) -> Step {
        let total: u32 = WEIGHTS.iter().map(|w| w.1).sum();
        let mut roll = self.rng.below(total as usize) as u32;
        let mut choice = Choice::Reap;
        for (c, w) in WEIGHTS {
            if roll < w {
                choice = c;
                break;
            }
            roll -= w;
        }
        // A device does work only on a command it has; without one, the
        // step submits a command instead.
        if matches!(choice, Choice::Access | Choice::Finish | Choice::Forge) && self.working().is_empty() {
            choice = Choice::Submit;
        }
        let any: Want = |_, _| true;
        let untyped: Want = |_, o| matches!(o.kind, Kind::Untyped { .. });
        let frame: Want = |_, o| o.kind == Kind::Frame;
        let device: Want = |_, o| o.kind == Kind::Device;
        let endpoint: Want = |_, o| o.kind == Kind::Endpoint;
        let mapping: Want = |c, _| c.mapped.is_some();
        let needs: &[Want] = match choice {
            Choice::Retype => &[untyped],
            Choice::Transfer => &[endpoint],
            Choice::Write | Choice::Read => &[frame],
            Choice::Map => &[device, frame],
            Choice::Submit => &[device, mapping],
            Choice::DeleteQueue | Choice::Recreate | Choice::Reset => &[device],
            _ => &[any],
        };
        let s = self.actor(needs);
        match choice {
            Choice::Retype => {
                let untyped = self.pick_slot(s, untyped);
                let roll = self.rng.below(100);
                let kind = if roll < 70 {
                    Kind::Frame
                } else if roll < 85 {
                    Kind::Endpoint
                } else if roll < 95 {
                    Kind::Untyped { bits: 13 }
                } else {
                    Kind::Untyped { bits: 14 }
                };
                Step::Retype { s, untyped, kind }
            }
            Choice::Derive => {
                let src = self.pick_slot(s, any);
                let options = [
                    Rights::READ,
                    Rights::WRITE,
                    Rights::READ | Rights::WRITE,
                    Rights::ALL,
                    Rights::READ | Rights::GRANT,
                    Rights::WRITE | Rights::GRANT,
                    Rights::GRANT,
                    Rights::READ & Rights::WRITE,
                ];
                let rights = self.rng.pick(&options).unwrap_or(Rights::ALL);
                let badge = if self.rng.chance(10) { Some(1 + self.rng.below(100) as u64) } else { None };
                Step::Derive { s, src, rights, badge }
            }
            Choice::Transfer => {
                let endpoint = self.pick_slot(s, endpoint);
                let src = self.pick_slot(s, any);
                let to = self.rng.below(self.config.subjects);
                Step::Transfer { s, endpoint, src, to }
            }
            Choice::Delete => Step::Delete { s, slot: self.pick_slot(s, any) },
            Choice::Revoke => Step::Revoke { s, slot: self.pick_slot(s, any) },
            Choice::Write => {
                let slot = self.pick_slot(s, frame);
                let len = 1 + self.rng.below(16);
                let offset = self.rng.below(FRAME + 8);
                Step::Write { s, slot, offset, bytes: self.rng.bytes(len) }
            }
            Choice::Read => {
                let slot = self.pick_slot(s, frame);
                let len = 1 + self.rng.below(16);
                let offset = self.rng.below(FRAME + 8);
                Step::Read { s, slot, offset, len }
            }
            Choice::Map => {
                let device = self.pick_slot(s, device);
                let frame = self.pick_slot(s, frame);
                Step::Map { s, device, frame }
            }
            Choice::Submit => {
                let device = self.pick_slot(s, device);
                let mapping = self.pick_slot(s, mapping);
                let queues = self.gcap(s, device).and_then(|c| self.objects[c.object].device).map_or(1, |d| self.devices[d].queue_rings.len());
                let queue = self.rng.below(queues + 1);
                let op = if self.rng.chance(50) { Op::Read } else { Op::Write };
                Step::Submit { s, device, mapping, queue, op }
            }
            Choice::Access | Choice::Finish | Choice::Forge => {
                let working = self.working();
                let command = working[self.rng.below(working.len())];
                match choice {
                    Choice::Access => {
                        let len = 1 + self.rng.below(16);
                        let offset = self.rng.below(FRAME - len + 1);
                        Step::Access { command, offset, bytes: self.rng.bytes(len) }
                    }
                    Choice::Finish => Step::Finish { command },
                    _ => Step::Forge { command },
                }
            }
            Choice::Reap => self.reap_step(),
            Choice::DeleteQueue | Choice::Recreate => {
                let device = self.pick_slot(s, device);
                let queues = self.gcap(s, device).and_then(|c| self.objects[c.object].device).map_or(1, |d| self.devices[d].queue_rings.len());
                let queue = self.rng.below(queues + 1);
                if choice == Choice::DeleteQueue {
                    Step::DeleteQueue { s, device, queue }
                } else {
                    Step::Recreate { s, device, queue }
                }
            }
            Choice::Reset => Step::Reset { s, device: self.pick_slot(s, device) },
        }
    }

    fn reap_step(&mut self) -> Step {
        let d = self.rng.below(self.devices.len());
        let names: Vec<usize> = self.devices[d].rings.iter().map(|r| r.0).collect();
        let ring = if self.rng.chance(3) { 7 } else { self.rng.pick(&names).unwrap_or(0) };
        Step::Reap { d, ring }
    }
}
