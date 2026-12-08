//! Safe rules for handing the CPU between the firmware and the probe,
//! kept apart from the `unsafe` takeover code so they can be tested
//! natively (`handover_test.rs`). No `unsafe` in this file.

/// The type field of a busy 64-bit TSS descriptor (AMD64 APM vol. 2,
/// table 4-6): set by LTR.
pub const BUSY_TSS: u8 = 0xB;

/// Whose selector the task register holds when `take` starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TaskRegister {
    /// The firmware's: restore this selector at `release` (0 if none).
    Firmware(u16),
    /// The probe's own, left from an earlier release because the firmware
    /// had none: the firmware still has none.
    ProbeLeft,
    /// The probe's selector value, but the firmware's current GDT holds a
    /// busy TSS there, so the firmware may have loaded it itself. The
    /// takeover is declined.
    Ambiguous,
}

/// `seen` is what STR reads now; `left` is the selector the probe left in
/// TR at its last release, if the firmware's own was not put back; `desc_type`
/// is the type field of the firmware's current GDT entry at `seen`, if
/// that entry lies within its GDT.
pub fn task_register(seen: u16, left: Option<u16>, desc_type: Option<u8>) -> TaskRegister {
    match left {
        Some(l) if seen == l && desc_type == Some(BUSY_TSS) => TaskRegister::Ambiguous,
        Some(l) if seen == l => TaskRegister::ProbeLeft,
        _ => TaskRegister::Firmware(seen),
    }
}

/// What a release leaves for the next `take`: `None` if TR holds the
/// firmware's own selector again, else the selector now in TR.
pub fn left_after_release(firmware: u16, now: u16) -> Option<u16> {
    if firmware != 0 && now == firmware { None } else { Some(now) }
}
