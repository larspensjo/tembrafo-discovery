//! Boundary probe (R05, R06): a UEFI application that takes over one CPU and
//! measures what crossing each isolation boundary costs. See README.md.
//!
//! Everything that needs `unsafe` (firmware calls, descriptor tables, page
//! tables, model-specific registers, the system-call entry, user mode and the
//! second core, the Zen 3 mitigations, the microcode load) lives in `mod hw`,
//! in `probe_hw.rs` and its six `probe_hw_*.rs` children. The measurement
//! plan, the statistics, the choice of microcode patch and the report are
//! safe code.
#![no_std]
#![no_main]
#![deny(unsafe_code)]

#[path = "common.rs"]
#[allow(dead_code)]
mod common;
#[path = "ucode.rs"]
#[allow(dead_code)]
mod ucode;
#[path = "handover.rs"]
mod handover;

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
        i.tsc_hz, i.tsc_spread, Count(i.cpus)
    );
}

/// Called by `hw::efi_main` while the firmware still owns the machine,
/// because the second core is started through the firmware. Returns
/// whether every series ran.
fn cross_core(p: &mut hw::Probe, b: &mut hw::Bufs, targets: &[Option<hw::Target>; 2]) -> bool {
    let hz = p.info.tsc_hz;
    let _ = writeln!(p, "\n-- cross-core request and reply: two cache lines, one written by each side; round trip --");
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
    // Before any timing: LFENCE is made dispatch serializing here.
    let env = p.prepare_mitigations();
    report_env(p, &env);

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
    mitigations(p, b, &env);
}

fn yes(b: bool) -> &'static str {
    if b { "accepted" } else { "refused (#GP)" }
}

fn report_env(p: &mut hw::Probe, e: &hw::MitEnv) {
    let _ = writeln!(p, "\n-- mitigation state (R25), read after the probe took the CPU --");
    match e.ucode {
        Some(v) => { let _ = writeln!(p, "microcode patch level (MSR 0x8b): {:#010x}", v as u32); }
        None => { let _ = writeln!(p, "microcode patch level (MSR 0x8b): read refused (#GP)"); }
    }
    match (e.de_cfg, e.de_cfg_now) {
        (Some(a), Some(b)) => {
            let _ = writeln!(
                p,
                "DE_CFG (MSR 0xc0011029): {:#x} as found, {:#x} after setting bit 1; LFENCE serialize bit read back {}",
                a, b, (b >> 1) & 1
            );
        }
        _ => { let _ = writeln!(p, "DE_CFG (MSR 0xc0011029): read refused (#GP); LFENCE bit not set"); }
    }
    match e.spec_ctrl {
        Some(v) => {
            let _ = write!(p, "SPEC_CTRL (MSR 0x48): {:#x}; write of {:#x} (STIBP, SSBD) ", v, v | 6);
            match e.spec_ctrl_set {
                Some(r) => { let _ = write!(p, "accepted, read back {:#x}", r); }
                None => { let _ = write!(p, "refused (#GP)"); }
            }
            let _ = writeln!(p, "; original restored and read back: {}", e.spec_ctrl_writable);
        }
        None => { let _ = writeln!(p, "SPEC_CTRL (MSR 0x48): read refused (#GP)"); }
    }
    let _ = writeln!(p, "PRED_CMD (MSR 0x49) write: IBPB {}, SBPB {}", yes(e.ibpb), yes(e.sbpb));
    let _ = write!(p, "cpuid 0x80000008 ebx {:#010x}", e.cpuid_80000008_ebx);
    match e.cpuid_80000021_eax {
        Some(v) => { let _ = writeln!(p, ", 0x80000021 eax {:#010x}", v); }
        None => { let _ = writeln!(p, ", no leaf 0x80000021"); }
    }
    let _ = writeln!(
        p,
        "SRSO alias pair: untrain at {:#x}, safe return at {:#x} (xor {:#x})",
        e.untrain_at, e.safe_ret_at, e.untrain_at ^ e.safe_ret_at
    );
}

/// Blocks of operations per sample in the ring-0 part rows.
const PART_BLOCK: usize = 16;

fn mitigations(p: &mut hw::Probe, b: &mut hw::Bufs, e: &hw::MitEnv) {
    let hz = p.info.tsc_hz;
    let _ = writeln!(p, "\n== Zen 3 mitigations (R25), PCID off ==");
    p.set_pcid(hw::Pcid::Off);

    let _ = writeln!(
        p,
        "-- ring 0: parts, one call per operation, blocks of {}; subtract the bare call --",
        PART_BLOCK
    );
    let parts = [
        (hw::Part::Ret, true, "call + ret (bare)"),
        (hw::Part::Body, true, "body, plain ret"),
        (hw::Part::BodyThunk, true, "body, safe-RET return thunk"),
        (hw::Part::Untrain, true, "SRSO untrain (alias)"),
        (hw::Part::Verw, true, "VERW"),
        (hw::Part::Fill, true, "return fill, 32 calls"),
        (hw::Part::Ibpb, e.ibpb, "IBPB"),
        (hw::Part::IbpbFill, e.ibpb, "IBPB + return fill (write_ibpb)"),
        (hw::Part::Sbpb, e.sbpb, "SBPB"),
        (hw::Part::SpecCtrl, e.spec_ctrl_writable, "SPEC_CTRL write (STIBP+SSBD)"),
        (hw::Part::Cpuid, true, "CPUID leaf 0 (VM exit in a guest)"),
    ];
    for (part, ok, name) in parts {
        if !ok {
            let why = match part {
                hw::Part::SpecCtrl if e.spec_ctrl.is_none() => "SPEC_CTRL could not be read",
                hw::Part::SpecCtrl if e.spec_ctrl_accepted => {
                    "the write was accepted, but the original value was not restored and read back"
                }
                _ => "the MSR write was refused",
            };
            let _ = writeln!(p, "{:<34} skipped: {}", name, why);
            continue;
        }
        p.part(&mut b.s[..CR3_WARM + CR3_SAMPLES], part, PART_BLOCK, e);
        let s = summarize(&mut b.s[CR3_WARM..CR3_WARM + CR3_SAMPLES]);
        let _ = report_line(p, name, &s, PART_BLOCK as u64, hz);
    }

    let _ = writeln!(
        p,
        "-- ring 3: system call, blocks of {} alternating with the unmitigated asm path (call 4) --",
        USER_BLOCK
    );
    let sys = [
        (0u8, 4u8, true, "call 0, Rust dispatcher", "call 4, asm path, no mitigation"),
        (4, 5, true, "call 4", "call 5, VERW on exit"),
        (4, 6, true, "call 4", "call 6, safe RET"),
        (4, 7, e.ibpb, "call 4", "call 7, IBPB + fill on entry"),
        (4, 8, true, "call 4", "call 8, A: safe RET + VERW"),
        (4, 9, e.ibpb, "call 4", "call 9, B: IBPB entry + VERW"),
    ];
    for (c0, c1, ok, n0, n1) in sys {
        mit_pair(p, b, hw::Space::Two, (c0, c1), ok, n0, n1);
    }

    let _ = writeln!(
        p,
        "-- ring 3: thread switch round trip, other space, blocks of {}, alternating with call 10 --",
        USER_BLOCK
    );
    let sw = [
        (2u8, 10u8, true, "call 2, switch", "call 10, switch, no mitigation"),
        (10, 11, e.ibpb, "call 10", "call 11, A + IBPB at switch"),
        (10, 12, e.ibpb, "call 10", "call 12, B: IBPB entry + VERW"),
        (10, 13, e.ibpb, "call 10", "call 13, B + IBPB at switch"),
        (10, 14, e.ibpb, "call 10", "call 14, IBPB at switch only"),
    ];
    for (c0, c1, ok, n0, n1) in sw {
        mit_pair(p, b, hw::Space::Two, (c0, c1), ok, n0, n1);
    }
}

fn mit_pair(p: &mut hw::Probe, b: &mut hw::Bufs, sp: hw::Space, calls: (u8, u8), ok: bool, n0: &str, n1: &str) {
    if !ok {
        let _ = writeln!(p, "{:<34} skipped: the IBPB write was refused", n1);
        return;
    }
    p.user_run_calls(hw::UserMode::PairedBlock, sp, calls, &mut b.s[..2 * BLOCKS]);
    paired(p, b, 0, 2 * BLOCKS, USER_BLOCK, n0, n1, "second");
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
    paired(p, b, WARM, N, 1, "syscall without check", "syscall with cap check", "check");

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
    paired(p, b, 0, 2 * BLOCKS, USER_BLOCK, "syscall block without check", "syscall block with cap check", "check");
}

/// Splits an interleaved series (even samples: the first call, odd: the
/// second) and reports each half and the paired difference.
#[allow(clippy::too_many_arguments)]
fn paired(p: &mut hw::Probe, b: &mut hw::Bufs, skip: usize, n: usize, per: u64, n0: &str, n1: &str, slower: &str) {
    let hz = p.info.tsc_hz;
    let src = &b.s[skip..skip + n];
    let (d_x1000, larger) = paired_diff(src, b.scratch, per);
    let half = n / 2;
    let (even, odd) = b.s2.split_at_mut(half);
    deinterleave(src, even, &mut odd[..half]);
    let s0 = summarize(even);
    let s1 = summarize(&mut odd[..half]);
    let _ = report_line(p, n0, &s0, per, hz);
    let _ = report_line(p, n1, &s1, per, hz);
    let mean_diff = s1.mean_x1000 as i64 - s0.mean_x1000 as i64;
    let _ = writeln!(
        p,
        "{:<34} median pair diff {} ns, mean diff {} ns per op; {} slower in {}.{}% of pairs",
        "  paired difference",
        NsDiff { ticks_x1000: d_x1000, tsc_hz: hz },
        NsDiff { ticks_x1000: mean_diff / per as i64, tsc_hz: hz },
        slower,
        larger / 10,
        larger % 10
    );
}

/// Called by `hw::efi_main` while the firmware owns the machine: reads the
/// microcode file from the boot volume and picks the patch for this CPU.
/// `Ok(None)` means only phase 1 runs; `Err(())` means also that the run
/// is incomplete, because a firmware call failed (a missing file is not
/// such a failure).
fn microcode_plan(p: &mut hw::Probe) -> Result<Option<ucode::Patch<'static>>, ()> {
    let _ = writeln!(p, "
-- microcode loader (R25): {} on the boot volume --", hw::MICROCODE_FILE);
    let file = match p.read_microcode_file() {
        Ok(f) => f,
        Err(e) if e.incomplete() => {
            let _ = writeln!(p, "{}; no load, phase 1 only; the run is incomplete", e);
            return Err(());
        }
        Err(e) => {
            let _ = writeln!(p, "{}; no load, phase 1 only", e);
            return Ok(None);
        }
    };
    let _ = writeln!(p, "file: {} bytes, sha256 {}", file.len(), ucode::Hex(&ucode::sha256(file)));
    let cpu = p.info.cpuid1_eax;
    let m = match ucode::find(file, cpu) {
        Ok(m) => m,
        Err(r) => {
            let _ = writeln!(p, "cpuid {:#010x}: {}; no load, phase 1 only", cpu, r);
            return Ok(None);
        }
    };
    let _ = writeln!(
        p,
        "patch {:#010x} for cpuid {:#010x}: container at {}, patch at {}, {} bytes, date {:08x}, proc_rev_id {:#06x}",
        m.id, cpu, m.container, m.offset, m.bytes.len(), m.date, m.proc_rev_id
    );
    let _ = writeln!(p, "patch sha256 {}", ucode::Hex(&m.sha256));
    match ucode::verify(&m) {
        Ok(()) => {
            let _ = writeln!(p, "digest matches Linux v7.3 amd_shas.c; loaded after phase 1");
            Ok(Some(m))
        }
        Err(r) => {
            let _ = writeln!(p, "{}; no load, phase 1 only", r);
            Ok(None)
        }
    }
}

fn core_name(c: &hw::CoreLoad) -> hw::Name {
    let mut name = hw::Name::new();
    match c.target {
        None => { let _ = write!(name, "boot processor"); }
        Some(t) => { let _ = write!(name, "cpu {} ({})", t.number, t.relation); }
    }
    name
}

/// Reports the patch level every measured processor read before phase 1,
/// with nothing written yet. `Phase2` here means the load may go ahead
/// after phase 1: every level was read and they agree.
fn report_levels(p: &mut hw::Probe, cores: &hw::Cores) -> ucode::Decision {
    let _ = writeln!(p, "\n-- patch level (MSR 0x8b) before phase 1, read only, on every processor the probe uses --");
    let mut levels = [None; 3];
    let mut n = 0;
    let mut failed = false;
    for c in cores.iter().flatten() {
        let _ = write!(p, "{:<38} {}", core_name(c).as_str(), Level(c.core.firmware));
        match c.error {
            Some(e) => { let _ = writeln!(p, "; {}", e); }
            None => { let _ = writeln!(p); }
        }
        failed |= c.core.failed;
        levels[n] = c.core.firmware;
        n += 1;
    }
    if failed {
        let _ = writeln!(p, "no load: a processor could not be reached");
        return ucode::Decision::Failed;
    }
    match ucode::uniform(&levels[..n]) {
        Some(_) => ucode::Decision::Phase2,
        None => {
            let _ = writeln!(p, "no load: the levels were not all read, or differ; phase 1 only");
            ucode::Decision::Refused
        }
    }
}

/// Reports the patch level before phase 1, just before the write and
/// after it on every processor the probe uses, and decides with
/// `ucode::decide` whether phase 2 runs.
fn report_load(p: &mut hw::Probe, cores: &hw::Cores, r: &hw::LoadReport, id: u32) -> ucode::Decision {
    let _ = writeln!(p, "\n-- microcode load: patch level (MSR 0x8b) before phase 1, before the write and after it --");
    if let Some(e) = r.take_error {
        let _ = writeln!(p, "boot processor not reached: {}", e);
    }
    if !r.handover_ok {
        let _ = writeln!(p, "the CPU did not go back to the firmware as it was after the boot processor's load");
    }
    let mut all = [ucode::Core::new(); 3];
    let mut n = 0;
    for c in cores.iter().flatten() {
        let what = match c.core.written {
            ucode::Written::NotTried => "not written",
            ucode::Written::NotNewer => "not written (level too high)",
            ucode::Written::Accepted => "written",
            ucode::Written::Refused => "write refused (#GP)",
        };
        let _ = write!(
            p,
            "{:<38} before phase 1 {}, before write {}, {}, after {}",
            core_name(c).as_str(),
            Level(c.core.firmware),
            Level(c.core.before),
            what,
            Level(c.core.after)
        );
        match c.error {
            Some(e) => { let _ = writeln!(p, "; {}", e); }
            None => { let _ = writeln!(p); }
        }
        all[n] = c.core;
        n += 1;
    }
    let d = ucode::decide(&all[..n], id);
    match d {
        ucode::Decision::Phase2 => {
            let _ = writeln!(p, "every processor the probe uses was written and reads back {:#010x}; until the next reset", id);
        }
        ucode::Decision::Refused => {
            let _ = writeln!(
                p,
                "REFUSED: phase 2 needs one level on every processor before phase 1, below {:#010x}, then every processor written and reading back {:#010x}",
                id, id
            );
        }
        ucode::Decision::Partial => {
            let _ = writeln!(
                p,
                "PARTIAL: phase 2 cannot run, but a processor's level changed or may have; the processors may disagree until the next reset; the run is incomplete"
            );
        }
        ucode::Decision::Failed => {
            let _ = writeln!(p, "FAILED: the load could not be carried out on every processor; the run is incomplete");
        }
    }
    if matches!(d, ucode::Decision::Partial | ucode::Decision::Failed) {
        for c in cores.iter().flatten() {
            let what = match ucode::change(&c.core) {
                ucode::Change::Unchanged => continue,
                ucode::Change::Changed => "level changed",
                ucode::Change::Uncertain => "write accepted, resulting level unknown",
            };
            let _ = writeln!(p, "  {:<36} {}, now {}", core_name(c).as_str(), what, Level(c.core.after));
        }
    }
    d
}

struct Level(Option<u32>);
impl core::fmt::Display for Level {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(v) => write!(f, "{:#010x}", v),
            None => write!(f, "unread"),
        }
    }
}

struct Count(Option<usize>);
impl core::fmt::Display for Count {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(n) => write!(f, "{}", n),
            None => write!(f, "unknown (the firmware's MP services could not be asked)"),
        }
    }
}

// Everything that needs `unsafe` lives in `probe_hw.rs` and its six
// `probe_hw_*.rs` children, the one module allowed to use it.
#[path = "probe_hw.rs"]
#[allow(unsafe_code)]
mod hw;
