//! Boundary probe (R05, R06): a UEFI application that takes over one CPU and
//! measures what crossing each isolation boundary costs. See README.md.
//!
//! Everything that needs `unsafe` (firmware calls, descriptor tables, page
//! tables, model-specific registers, the system-call entry, user mode and the
//! second core) lives in `mod hw`, in `probe_hw.rs` and its four
//! `probe_hw_*.rs` children. The measurement plan, the statistics and the
//! report are safe code.
#![no_std]
#![no_main]
#![deny(unsafe_code)]

#[path = "common.rs"]
#[allow(dead_code)]
mod common;

use common::*;
use core::fmt::Write;

/// Samples discarded at the start of each series.
const WARM: usize = 10_000;
/// Samples kept per series of single operations.
const N: usize = 100_000;
/// Samples per series of blocks.
const BLOCKS: usize = 2_000;
/// Operations per block in user mode (must match the `64` in the user code).
const USER_BLOCK: u64 = 64;
/// Pages touched after an address-space switch.
const TOUCHES: [usize; 5] = [0, 1, 8, 32, 128];
/// Switches per sample in ring 0. The TSC advances in steps (34 ticks on
/// the workstation), so single switches are timed only to about 10 ns.
const CR3_BLOCK: usize = 16;
/// Samples per ring-0 series of blocks, after `CR3_WARM` discarded ones.
const CR3_SAMPLES: usize = 10_000;
const CR3_WARM: usize = 1_000;

/// Called by `hw::efi_main` while the firmware still owns the machine.
fn report_header(p: &mut hw::Probe) {
    let i = p.info;
    let _ = writeln!(p, "== boundary probe (R05, R06), experiments/boundary-probe ==");
    let _ = writeln!(p, "cpu: {}", hw::as_str(&i.brand));
    let _ = writeln!(
        p,
        "cpuid: family {:#x} model {:#x} stepping {}; hypervisor bit {} vendor '{}'",
        i.family, i.model, i.stepping, i.hypervisor, hw::as_str(&i.hv_vendor)
    );
    let _ = writeln!(
        p,
        "features: invariant tsc {}, rdtscp {}, pcid {}, invpcid {}, pge {}, 1 GiB pages {}",
        i.invariant_tsc, i.rdtscp, i.pcid, i.invpcid, i.pge, i.pdpe1gb
    );
    let lfence = match i.lfence_serializing {
        Some(true) => "true",
        Some(false) => "false",
        None => "unknown (no CPUID leaf 0x80000021)",
    };
    let _ = writeln!(p, "lfence always dispatch serializing: {}", lfence);
    let _ = writeln!(
        p,
        "tsc: {} Hz from 3 x 100 ms firmware Stall (spread {} Hz); logical processors {}",
        i.tsc_hz, i.tsc_spread, i.cpus
    );
}

/// Called by `hw::efi_main` while the firmware still owns the machine,
/// because the second core is started through the firmware. Returns
/// whether every series ran.
fn cross_core(p: &mut hw::Probe, b: &mut hw::Bufs) -> bool {
    let hz = p.info.tsc_hz;
    let _ = writeln!(p, "\n-- cross-core request and reply: two cache lines, one written by each side; round trip --");
    let targets = p.ap_targets();
    let mut any = false;
    let mut complete = true;
    for t in targets.iter().flatten() {
        any = true;
        for (per, warm, n) in [(1usize, WARM, N), (USER_BLOCK as usize, BLOCKS / 10, BLOCKS)] {
            let buf = &mut b.s[..warm + n];
            match p.pingpong(t.number, buf, per) {
                Ok(()) => {
                    let s = summarize(&mut buf[warm..]);
                    let mut name = hw::Name::new();
                    let block = if per > 1 { " block" } else { "" };
                    let _ = write!(name, "cpu {} ({}){}", t.number, t.relation, block);
                    let _ = report_line(p, name.as_str(), &s, per as u64, hz);
                }
                Err(e) => {
                    complete = false;
                    let _ = writeln!(p, "cpu {} ({}): {}", t.number, t.relation, e);
                }
            }
        }
    }
    if !any {
        let _ = writeln!(p, "no second processor available");
    }
    complete
}

/// Called by `hw::efi_main` after the probe owns the CPU.
fn measure(p: &mut hw::Probe, b: &mut hw::Bufs) {
    let hz = p.info.tsc_hz;

    let _ = writeln!(p, "\n-- timer: empty interval, the start read then the end read (ring 0) --");
    hw::timer_pairs(&mut b.s[..WARM + N]);
    let s = summarize(&mut b.s[WARM..WARM + N]);
    let _ = report_line(p, "empty interval", &s, 1, hz);

    let _ = writeln!(p, "\n-- calls in one address space, blocks of {} dependent calls (ring 0) --", CALLS_PER_BLOCK);
    let kinds = [
        (CallKind::Inline, "inlined body (loop alone)"),
        (CallKind::Direct, "direct call"),
        (CallKind::Indirect, "indirect call (fn pointer)"),
        (CallKind::Dyn, "trait-object call"),
        (CallKind::Lookup, "indirect call to slot lookup"),
        (CallKind::CapCheck, "indirect call to cap check"),
    ];
    for (kind, name) in kinds {
        let x = time_calls::<hw::Tsc>(&mut b.s[..BLOCKS], kind, p.caps());
        let s = summarize(&mut b.s[..BLOCKS]);
        let _ = report_line(p, name, &s, CALLS_PER_BLOCK, hz);
        core::hint::black_box(x);
    }

    for mode in [hw::Pcid::Off, hw::Pcid::NoFlush, hw::Pcid::Flush] {
        spaces(p, b, mode);
    }
}

fn spaces(p: &mut hw::Probe, b: &mut hw::Bufs, mode: hw::Pcid) {
    let hz = p.info.tsc_hz;
    let _ = writeln!(p, "\n== address spaces with PCID {} ==", mode.name());
    if !p.set_pcid(mode) {
        let _ = writeln!(p, "skipped: the CPU reports no PCID");
        return;
    }

    let _ = writeln!(
        p,
        "-- ring 0: optional CR3 switch, then read one word in each of k user pages; blocks of {} --",
        CR3_BLOCK
    );
    for touch in TOUCHES {
        for switch in [false, true] {
            p.cr3_switch(&mut b.s[..CR3_WARM + CR3_SAMPLES], touch, switch, CR3_BLOCK);
            let s = summarize(&mut b.s[CR3_WARM..CR3_WARM + CR3_SAMPLES]);
            let mut name = hw::Name::new();
            let _ = write!(name, "{} k={}", if switch { "switch+touch" } else { "touch only  " }, touch);
            let _ = report_line(p, name.as_str(), &s, CR3_BLOCK as u64, hz);
        }
    }

    let _ = writeln!(p, "-- ring 3: one operation per sample --");
    let single = [
        (hw::UserMode::Empty, hw::Space::Two, "empty (timer overhead)"),
        (hw::UserMode::Int80, hw::Space::Two, "int 0x80 + iretq"),
        (hw::UserMode::Switch, hw::Space::One, "switch, same space (no CR3)"),
        (hw::UserMode::Switch, hw::Space::Two, "switch, other space (CR3)"),
    ];
    for (um, sp, name) in single {
        p.user_run(um, sp, &mut b.s[..WARM + N]);
        let s = summarize(&mut b.s[WARM..WARM + N]);
        let _ = report_line(p, name, &s, 1, hz);
    }

    // Paired: system call 0 (no check) and 1 (capability check) alternate.
    p.user_run(hw::UserMode::Paired, hw::Space::Two, &mut b.s[..WARM + N]);
    paired(p, b, WARM, N, 1, "syscall");

    let _ = writeln!(p, "-- ring 3: blocks of {} operations per sample --", USER_BLOCK);
    let blocks = [
        (hw::UserMode::EmptyBlock, hw::Space::Two, "empty block (loop overhead)"),
        (hw::UserMode::Int80Block, hw::Space::Two, "int 0x80 block"),
        (hw::UserMode::SwitchBlock, hw::Space::One, "switch block, same space"),
        (hw::UserMode::SwitchBlock, hw::Space::Two, "switch block, other space"),
    ];
    for (um, sp, name) in blocks {
        p.user_run(um, sp, &mut b.s[..BLOCKS]);
        let s = summarize(&mut b.s[..BLOCKS]);
        let _ = report_line(p, name, &s, USER_BLOCK, hz);
    }
    p.user_run(hw::UserMode::PairedBlock, hw::Space::Two, &mut b.s[..2 * BLOCKS]);
    paired(p, b, 0, 2 * BLOCKS, USER_BLOCK, "syscall block");
}

/// Splits an interleaved series (even samples: call 0, odd: call 1) and
/// reports each half and the paired difference.
fn paired(p: &mut hw::Probe, b: &mut hw::Bufs, skip: usize, n: usize, per: u64, what: &str) {
    let hz = p.info.tsc_hz;
    let src = &b.s[skip..skip + n];
    let (d_x1000, larger) = paired_diff(src, b.scratch, per);
    let half = n / 2;
    let (even, odd) = b.s2.split_at_mut(half);
    deinterleave(src, even, &mut odd[..half]);
    let s0 = summarize(even);
    let s1 = summarize(&mut odd[..half]);
    let mut name = hw::Name::new();
    let _ = write!(name, "{} without check", what);
    let _ = report_line(p, name.as_str(), &s0, per, hz);
    let mut name = hw::Name::new();
    let _ = write!(name, "{} with cap check", what);
    let _ = report_line(p, name.as_str(), &s1, per, hz);
    let mean_diff = s1.mean_x1000 as i64 - s0.mean_x1000 as i64;
    let _ = writeln!(
        p,
        "{:<34} median pair diff {} ns, mean diff {} ns per op; check slower in {}.{}% of pairs",
        "  paired difference",
        NsDiff { ticks_x1000: d_x1000, tsc_hz: hz },
        NsDiff { ticks_x1000: mean_diff / per as i64, tsc_hz: hz },
        larger / 10,
        larger % 10
    );
}

// Everything that needs `unsafe` lives in `probe_hw.rs` and its four
// `probe_hw_*.rs` children, the one module allowed to use it.
#[path = "probe_hw.rs"]
#[allow(unsafe_code)]
mod hw;
