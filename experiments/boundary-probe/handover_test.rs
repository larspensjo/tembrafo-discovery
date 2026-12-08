//! Native tests of `handover.rs`. Build and run with `.\build.ps1 -Only ucode`.
#[path = "handover.rs"]
mod handover;

use handover::*;

const PROBE: u16 = 0x30; // the probe's TSS selector
const FW: u16 = 0x48;
const FW_NEW: u16 = 0x58;
const CODE: u8 = 0xA; // an execute/read code segment's type field

#[test]
fn the_first_take_keeps_what_str_reads() {
    assert_eq!(task_register(FW, None, Some(BUSY_TSS)), TaskRegister::Firmware(FW));
    assert_eq!(task_register(0, None, None), TaskRegister::Firmware(0));
}

#[test]
fn a_selector_the_probe_left_means_the_firmware_still_has_none() {
    assert_eq!(task_register(PROBE, Some(PROBE), Some(CODE)), TaskRegister::ProbeLeft);
    assert_eq!(task_register(PROBE, Some(PROBE), None), TaskRegister::ProbeLeft, "outside the firmware's GDT");
}

#[test]
fn a_new_firmware_selector_is_honoured() {
    // The firmware loaded its own TSS between two takes.
    assert_eq!(task_register(FW_NEW, Some(PROBE), Some(BUSY_TSS)), TaskRegister::Firmware(FW_NEW));
    // After a restore, a later take reads a different firmware selector.
    assert_eq!(task_register(FW_NEW, None, Some(BUSY_TSS)), TaskRegister::Firmware(FW_NEW));
}

#[test]
fn a_busy_tss_at_the_probes_selector_is_ambiguous() {
    assert_eq!(task_register(PROBE, Some(PROBE), Some(BUSY_TSS)), TaskRegister::Ambiguous);
}

#[test]
fn a_release_records_what_it_left() {
    assert_eq!(left_after_release(FW, FW), None, "the firmware's own selector restored");
    assert_eq!(left_after_release(0, PROBE), Some(PROBE), "the firmware had none");
    assert_eq!(left_after_release(FW, PROBE), Some(PROBE), "not restored");
}
