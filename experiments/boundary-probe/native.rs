//! Native cross-check for the boundary probe (R05, R06), run on Windows on
//! the same machine. See README.md.
//!
//! It repeats what Windows lets a user program measure: calls in one address
//! space, the capability check itself, a null system call, a cache-line
//! round trip between pinned threads, and a thread switch on one processor
//! within one process and across two processes.

#[path = "common.rs"]
#[allow(dead_code)]
mod common;

use common::*;
use std::ffi::c_void;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const WARM: usize = 10_000;
const N: usize = 100_000;
const BLOCKS: usize = 2_000;
const SYSCALL_BLOCK: u64 = 64;

// ---------------------------------------------------------------------------
// Windows interfaces
// ---------------------------------------------------------------------------

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThread() -> Handle;
    fn SetThreadAffinityMask(thread: Handle, mask: usize) -> usize;
    fn SetThreadPriority(thread: Handle, priority: i32) -> i32;
    fn QueryPerformanceCounter(count: *mut i64) -> i32;
    fn QueryPerformanceFrequency(freq: *mut i64) -> i32;
    fn GetLogicalProcessorInformation(buf: *mut u8, len: *mut u32) -> i32;
    fn CreateEventW(attrs: *mut c_void, manual: i32, initial: i32, name: *const u16) -> Handle;
    fn SetEvent(ev: Handle) -> i32;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn SignalObjectAndWait(signal: Handle, wait: Handle, ms: u32, alertable: i32) -> u32;
    fn GetModuleHandleA(name: *const u8) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *mut c_void;
}

const INFINITE: u32 = 0xFFFF_FFFF;
const THREAD_PRIORITY_HIGHEST: i32 = 2;

fn pin(cpu: usize) {
    unsafe {
        let t = GetCurrentThread();
        if SetThreadAffinityMask(t, 1usize << cpu) == 0 {
            panic!("cannot pin to logical processor {cpu}");
        }
        SetThreadPriority(t, THREAD_PRIORITY_HIGHEST);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn event(name: &str) -> Handle {
    let w = wide(name);
    let h = unsafe { CreateEventW(std::ptr::null_mut(), 0, 0, w.as_ptr()) };
    assert!(!h.is_null(), "CreateEventW failed");
    h
}

#[derive(Clone, Copy)]
struct SendHandle(Handle);
unsafe impl Send for SendHandle {}

/// Logical-processor masks of each physical core.
fn core_masks() -> Vec<usize> {
    let mut len = 0u32;
    unsafe { GetLogicalProcessorInformation(std::ptr::null_mut(), &mut len) };
    let mut buf = vec![0u8; len as usize];
    assert!(unsafe { GetLogicalProcessorInformation(buf.as_mut_ptr(), &mut len) } != 0);
    // SYSTEM_LOGICAL_PROCESSOR_INFORMATION: mask (8), relationship (4),
    // padding (4), union (16) = 32 bytes; relationship 0 is a core.
    buf.chunks_exact(32)
        .filter(|e| u32::from_le_bytes(e[8..12].try_into().unwrap()) == 0)
        .map(|e| usize::from_le_bytes(e[0..8].try_into().unwrap()))
        .collect()
}

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

// The same reads as the probe's (probe_hw.rs): RDTSC is not serializing,
// LFENCE orders it where LFENCE is dispatch serializing, and without
// `nomem` each read is a compiler barrier for memory accesses.

/// Closes a timed interval: earlier instructions finish before the read.
#[inline(always)]
fn tsc() -> u64 {
    let (lo, hi): (u32, u32);
    unsafe { std::arch::asm!("lfence", "rdtsc", out("eax") lo, out("edx") hi, options(nostack)) };
    ((hi as u64) << 32) | lo as u64
}

/// Opens a timed interval: earlier instructions finish before the read,
/// and later ones wait for it.
#[inline(always)]
fn tsc_start() -> u64 {
    let (lo, hi): (u32, u32);
    unsafe { std::arch::asm!("lfence", "rdtsc", "lfence", out("eax") lo, out("edx") hi, options(nostack)) };
    ((hi as u64) << 32) | lo as u64
}

struct Tsc;
impl Clock for Tsc {
    #[inline(always)]
    fn start() -> u64 {
        tsc_start()
    }
    #[inline(always)]
    fn end() -> u64 {
        tsc()
    }
}

/// LFENCE always dispatch serializing: CPUID Fn8000_0021 EAX bit 2, or
/// `None` where the leaf does not exist.
fn lfence_always_serializing() -> Option<bool> {
    use std::arch::x86_64::__cpuid;
    if __cpuid(0x8000_0000).eax < 0x8000_0021 {
        return None;
    }
    Some(__cpuid(0x8000_0021).eax & (1 << 2) != 0)
}

fn tsc_hz() -> (u64, u64) {
    let mut f = 0i64;
    unsafe { QueryPerformanceFrequency(&mut f) };
    let mut v = Vec::new();
    for _ in 0..3 {
        let (mut q0, mut q1) = (0i64, 0i64);
        unsafe { QueryPerformanceCounter(&mut q0) };
        let t0 = tsc();
        loop {
            unsafe { QueryPerformanceCounter(&mut q1) };
            if q1 - q0 >= f / 5 {
                break;
            }
        }
        let t1 = tsc();
        v.push(((t1 - t0) as u128 * f as u128 / (q1 - q0) as u128) as u64);
    }
    v.sort_unstable();
    (v[1], v[2] - v[0])
}

// ---------------------------------------------------------------------------
// Measurements
// ---------------------------------------------------------------------------

#[repr(align(64))]
struct Line(AtomicU64);
static PING: Line = Line(AtomicU64::new(0));
static PONG: Line = Line(AtomicU64::new(0));
static STOP: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);

/// Request and reply between processors `a` and `b` over two cache lines:
/// `a` writes PING and waits for PONG; `b` waits for PING and writes PONG.
/// `per` round trips per sample.
fn pingpong(a: usize, b: usize, out: &mut [u32], per: usize) {
    PING.0.store(0, Ordering::SeqCst);
    PONG.0.store(0, Ordering::SeqCst);
    STOP.store(false, Ordering::SeqCst);
    READY.store(false, Ordering::SeqCst);
    let responder = std::thread::spawn(move || {
        pin(b);
        READY.store(true, Ordering::Release);
        let mut expect = 1u64;
        loop {
            if PING.0.load(Ordering::Acquire) == expect {
                PONG.0.store(expect, Ordering::Release);
                expect += 1;
            } else if STOP.load(Ordering::Relaxed) {
                break;
            }
        }
    });
    pin(a);
    while !READY.load(Ordering::Acquire) {}
    let mut seq = 0u64;
    for o in out.iter_mut() {
        let t0 = tsc_start();
        for _ in 0..per {
            seq += 1;
            PING.0.store(seq, Ordering::Release);
            while PONG.0.load(Ordering::Acquire) != seq {}
        }
        *o = (tsc() - t0) as u32;
    }
    STOP.store(true, Ordering::SeqCst);
    responder.join().unwrap();
}

/// Event ping-pong with a partner on the same logical processor; each
/// sample is one round trip, two thread switches.
fn switch_round_trips(cpu: usize, out: &mut [u32], other_process: bool) {
    let tag = format!("Local\\boundary-probe-{}-{}", std::process::id(), other_process as u8);
    let (a, b) = (event(&format!("{tag}-a")), event(&format!("{tag}-b")));
    let total = out.len();
    let partner: Box<dyn FnOnce()> = if other_process {
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .args(["partner", &tag, &cpu.to_string(), &total.to_string()])
            .spawn()
            .expect("spawn partner");
        Box::new(move || {
            let s = child.wait().unwrap();
            assert!(s.success(), "partner failed");
        })
    } else {
        let (sa, sb) = (SendHandle(a), SendHandle(b));
        let t = std::thread::spawn(move || {
            let (sa, sb) = (sa, sb);
            partner_loop(cpu, sa.0, sb.0, total)
        });
        Box::new(move || t.join().unwrap())
    };
    pin(cpu);
    for o in out.iter_mut() {
        let t0 = tsc_start();
        unsafe { SignalObjectAndWait(a, b, INFINITE, 0) };
        *o = (tsc() - t0) as u32;
    }
    partner();
}

fn partner_loop(cpu: usize, a: Handle, b: Handle, total: usize) {
    pin(cpu);
    unsafe {
        WaitForSingleObject(a, INFINITE);
        for _ in 0..total - 1 {
            SignalObjectAndWait(b, a, INFINITE, 0);
        }
        SetEvent(b);
    }
}

fn report_paired(name: &str, src: &[u32], per: u64, hz: u64) {
    let mut scratch = vec![0i64; src.len() / 2];
    let (d, larger) = paired_diff(src, &mut scratch, per);
    let half = src.len() / 2;
    let (mut even, mut odd) = (vec![0u32; half], vec![0u32; half]);
    deinterleave(src, &mut even, &mut odd);
    let s0 = summarize(&mut even);
    let s1 = summarize(&mut odd);
    let mut out = String::new();
    let _ = report_line(&mut out, &format!("{name} without check"), &s0, per, hz);
    let _ = report_line(&mut out, &format!("{name} with cap check"), &s1, per, hz);
    let mean = s1.mean_x1000 as i64 - s0.mean_x1000 as i64;
    print!("{out}");
    println!(
        "{:<34} median pair diff {} ns, mean diff {} ns per op; check slower in {}.{}% of pairs",
        "  paired difference",
        NsDiff { ticks_x1000: d, tsc_hz: hz },
        NsDiff { ticks_x1000: mean / per as i64, tsc_hz: hz },
        larger / 10,
        larger % 10
    );
}

fn line(name: &str, s: &mut [u32], per: u64, hz: u64) {
    let sum = summarize(s);
    let mut out = String::new();
    let _ = report_line(&mut out, name, &sum, per, hz);
    print!("{out}");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 5 && args[1] == "partner" {
        let (a, b) = (event(&format!("{}-a", args[2])), event(&format!("{}-b", args[2])));
        partner_loop(args[3].parse().unwrap(), a, b, args[4].parse().unwrap());
        return;
    }

    // Logical processor 0 takes most interrupts, so measure from the first
    // logical processor of the second core (processor 2 with SMT on).
    let masks = core_masks();
    assert!(masks.len() >= 2 && masks.iter().all(|&m| m != 0), "need two cores");
    let home = masks[1].trailing_zeros() as usize;
    pin(home);
    let (hz, spread) = tsc_hz();
    println!("== boundary probe native cross-check (Windows), experiments/boundary-probe ==");
    println!("tsc: {hz} Hz against QueryPerformanceCounter, 3 x 200 ms (spread {spread} Hz)");
    let lfence = match lfence_always_serializing() {
        Some(true) => "true",
        Some(false) => "false",
        None => "unknown (no CPUID leaf 0x80000021)",
    };
    println!("lfence always dispatch serializing: {lfence}");
    print!("core masks:");
    for m in &masks {
        print!(" {m:#x}");
    }
    println!("; home processor {home}");

    let mut buf = vec![0u32; WARM + N];

    println!("\n-- timer: empty interval, the start read then the end read --");
    for o in buf.iter_mut() {
        let t0 = tsc_start();
        let t1 = tsc();
        *o = (t1 - t0) as u32;
    }
    line("empty interval", &mut buf[WARM..], 1, hz);

    let mut table = [EMPTY_SLOT; SLOTS];
    fill_table(&mut table, tsc());

    println!("\n-- calls in one address space, blocks of {CALLS_PER_BLOCK} dependent calls --");
    let kinds = [
        (CallKind::Inline, "inlined body (loop alone)"),
        (CallKind::Direct, "direct call"),
        (CallKind::Indirect, "indirect call (fn pointer)"),
        (CallKind::Dyn, "trait-object call"),
        (CallKind::Lookup, "indirect call to slot lookup"),
        (CallKind::CapCheck, "indirect call to cap check"),
    ];
    for (kind, name) in kinds {
        let x = time_calls::<Tsc>(&mut buf[..BLOCKS], kind, &table);
        black_box(x);
        line(name, &mut buf[..BLOCKS], CALLS_PER_BLOCK, hz);
    }

    println!("\n-- the probe's system-call body through a pointer, blocks of {SYSCALL_BLOCK}, alternating --");
    let body = black_box(syscall_body as fn(&[Slot], u64, u64, u64) -> u64);
    let mut sink = 0u64;
    let mut pairs = vec![0u32; 2 * BLOCKS];
    for (i, o) in pairs.iter_mut().enumerate() {
        let nr = (i & 1) as u64;
        let t0 = tsc_start();
        for _ in 0..SYSCALL_BLOCK {
            sink = sink.wrapping_add(body(&table, nr, TEST_SLOT, TEST_RIGHTS));
        }
        *o = (tsc() - t0) as u32;
    }
    black_box(sink);
    report_paired("body block", &pairs, SYSCALL_BLOCK, hz);

    println!("\n-- null system call: NtTestAlert --");
    let nt_test_alert: extern "system" fn() -> i32 = unsafe {
        let ntdll = GetModuleHandleA(b"ntdll.dll\0".as_ptr());
        let p = GetProcAddress(ntdll, b"NtTestAlert\0".as_ptr());
        assert!(!p.is_null());
        std::mem::transmute(p)
    };
    for o in buf.iter_mut() {
        let t0 = tsc_start();
        nt_test_alert();
        *o = (tsc() - t0) as u32;
    }
    line("NtTestAlert", &mut buf[WARM..], 1, hz);
    let mut blocks = vec![0u32; BLOCKS];
    for o in blocks.iter_mut() {
        let t0 = tsc_start();
        for _ in 0..SYSCALL_BLOCK {
            nt_test_alert();
        }
        *o = (tsc() - t0) as u32;
    }
    line("NtTestAlert block", &mut blocks, SYSCALL_BLOCK, hz);

    println!("\n-- cross-core request and reply: two cache lines, one written by each side; round trip --");
    // The other logical processor of the home core, if SMT gives it one.
    let sibling = masks
        .iter()
        .find(|m| *m & (1 << home) != 0)
        .map(|m| m & !(1 << home))
        .filter(|&rest| rest != 0)
        .map(|rest| rest.trailing_zeros() as usize);
    let others: Vec<usize> = masks
        .iter()
        .filter(|m| *m & (1 << home) == 0)
        .map(|m| m.trailing_zeros() as usize)
        .collect();
    let mut targets = Vec::new();
    if let Some(s) = sibling {
        targets.push((s, "same core, other SMT thread"));
    }
    // Three other cores, skipping core 0.
    for &o in others.iter().skip(1).step_by(2).take(3) {
        targets.push((o, "other core"));
    }
    for (cpu, rel) in targets {
        pingpong(home, cpu, &mut buf, 1);
        line(&format!("cpu {home} -> {cpu} ({rel})"), &mut buf[WARM..], 1, hz);
        let mut blocks = vec![0u32; BLOCKS + BLOCKS / 10];
        pingpong(home, cpu, &mut blocks, SYSCALL_BLOCK as usize);
        line(&format!("cpu {home} -> {cpu} ({rel}) block"), &mut blocks[BLOCKS / 10..], SYSCALL_BLOCK, hz);
    }
    pin(home);

    println!("\n-- thread switch on one logical processor: event round trip (two switches) --");
    switch_round_trips(home, &mut buf, false);
    line("same process (no CR3 change)", &mut buf[WARM..], 1, hz);
    switch_round_trips(home, &mut buf, true);
    line("two processes (CR3 change)", &mut buf[WARM..], 1, hz);

    println!("\n== done ==");
}
