//! Hardware half of the boundary probe: everything that needs `unsafe`:
//! firmware calls, descriptor tables, page tables, model-specific
//! registers, the system-call entry, user mode and the second core.
//! `probe.rs` includes `probe_hw.rs` and its five `probe_hw_*.rs` children
//! as `mod hw`; module `hw` (all six files) is the one module of the
//! probe allowed to use `unsafe`.

use super::common::{self, Slot, SLOTS};
use core::arch::asm;
use core::ffi::c_void;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};

#[path = "probe_hw_traps.rs"]
mod traps;
#[path = "probe_hw_firmware.rs"]
mod firmware;
#[path = "probe_hw_second_core.rs"]
mod second_core;
#[path = "probe_hw_takeover.rs"]
mod takeover;
#[path = "probe_hw_mitigations.rs"]
mod mitigations;
use self::traps::halt;
pub use self::mitigations::{MitEnv, Part};

// ----------------------------------------------------------------------
// Firmware interfaces (UEFI 2.x), only the members used here
// ----------------------------------------------------------------------

#[repr(C)]
pub struct Guid(u32, u16, u16, [u8; 8]);

const LOADED_IMAGE_GUID: Guid =
    Guid(0x5B1B31A1, 0x9562, 0x11d2, [0x8E, 0x3F, 0x00, 0xA0, 0xC9, 0x69, 0x72, 0x3B]);
const SIMPLE_FS_GUID: Guid =
    Guid(0x964E5B22, 0x6459, 0x11D2, [0x8E, 0x39, 0x00, 0xA0, 0xC9, 0x69, 0x72, 0x3B]);
const MP_SERVICES_GUID: Guid =
    Guid(0x3fdda605, 0xa76e, 0x4f46, [0xad, 0x29, 0x12, 0xf4, 0x53, 0x1b, 0x3d, 0x08]);

#[repr(C)]
struct TableHeader {
    signature: u64,
    revision: u32,
    size: u32,
    crc: u32,
    reserved: u32,
}

#[repr(C)]
pub struct SystemTable {
    hdr: TableHeader,
    vendor: *const u16,
    revision: u32,
    con_in_handle: *mut c_void,
    con_in: *mut c_void,
    con_out_handle: *mut c_void,
    con_out: *mut TextOut,
    stderr_handle: *mut c_void,
    stderr: *mut c_void,
    runtime: *mut c_void,
    boot: *mut BootServices,
}

#[repr(C)]
struct TextOut {
    reset: usize,
    output_string: extern "efiapi" fn(*mut TextOut, *const u16) -> usize,
}

type Efi = usize;

#[repr(C)]
struct BootServices {
    hdr: TableHeader,
    _tpl: [usize; 7], // RaiseTPL .. FreePool
    create_event: extern "efiapi" fn(u32, usize, *mut c_void, *mut c_void, *mut *mut c_void) -> Efi,
    _set_timer: usize,
    _wait_for_event: usize,
    _signal_event: usize,
    close_event: extern "efiapi" fn(*mut c_void) -> Efi,
    check_event: extern "efiapi" fn(*mut c_void) -> Efi,
    _protocols: [usize; 3], // InstallProtocolInterface .. UninstallProtocolInterface
    handle_protocol: extern "efiapi" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Efi,
    _mid: [usize; 10], // Reserved .. ExitBootServices
    _count: usize,     // GetNextMonotonicCount
    stall: extern "efiapi" fn(usize) -> Efi,
    set_watchdog_timer: extern "efiapi" fn(usize, u64, usize, *const u16) -> Efi,
    _late: [usize; 7], // ConnectController .. LocateHandleBuffer
    locate_protocol: extern "efiapi" fn(*const Guid, *mut c_void, *mut *mut c_void) -> Efi,
}

#[repr(C)]
struct MpServices {
    get_number_of_processors: extern "efiapi" fn(*mut MpServices, *mut usize, *mut usize) -> Efi,
    get_processor_info: extern "efiapi" fn(*mut MpServices, usize, *mut ProcessorInfo) -> Efi,
    _startup_all: usize,
    startup_this_ap: extern "efiapi" fn(
        *mut MpServices,
        extern "efiapi" fn(*mut c_void),
        usize,
        *mut c_void,
        usize,
        *mut c_void,
        *mut u8,
    ) -> Efi,
    _switch_bsp: usize,
    _enable_disable: usize,
    who_am_i: extern "efiapi" fn(*mut MpServices, *mut usize) -> Efi,
}

/// EFI_PROCESSOR_INFORMATION; the tail leaves room for the PI 1.7
/// extended topology.
#[repr(C)]
struct ProcessorInfo {
    id: u64,
    status: u32,
    package: u32,
    core: u32,
    thread: u32,
    tail: [u64; 12],
}

#[repr(C)]
struct LoadedImage {
    revision: u32,
    parent: *mut c_void,
    system_table: *mut c_void,
    device: *mut c_void,
}

#[repr(C)]
struct SimpleFs {
    revision: u64,
    open_volume: extern "efiapi" fn(*mut SimpleFs, *mut *mut File) -> Efi,
}

#[repr(C)]
struct File {
    revision: u64,
    open: extern "efiapi" fn(*mut File, *mut *mut File, *const u16, u64, u64) -> Efi,
    close: extern "efiapi" fn(*mut File) -> Efi,
    delete: extern "efiapi" fn(*mut File) -> Efi,
    _read: usize,
    write: extern "efiapi" fn(*mut File, *mut usize, *const u8) -> Efi,
}

// ----------------------------------------------------------------------
// Machine state owned by the probe
// ----------------------------------------------------------------------

#[repr(C, align(4096))]
#[derive(Clone, Copy)]
struct Page([u64; 512]);
const ZERO_PAGE: Page = Page([0; 512]);

static mut KPDPT: Page = ZERO_PAGE;
static mut KPD: [Page; 4] = [ZERO_PAGE; 4];
static mut PML4: [Page; 2] = [ZERO_PAGE; 2];
static mut UPDPT: [Page; 2] = [ZERO_PAGE; 2];
static mut UPD: [Page; 2] = [ZERO_PAGE; 2];
static mut UPT: [Page; 2] = [ZERO_PAGE; 2];
static mut UCODE: Page = ZERO_PAGE;
/// Pages 0..4: thread A's stack; 4..8: thread B's.
static mut USTACK: [Page; 8] = [ZERO_PAGE; 8];
/// User-mode sample buffer: 256 pages, 1 MiB.
static mut UDATA: [Page; 256] = [ZERO_PAGE; 256];
/// Kernel stack for system calls and interrupts from ring 3.
static mut KSTACK: [Page; 4] = [ZERO_PAGE; 4];

static mut GDT: [u64; 8] = [0; 8];
static mut IDT: [u64; 512] = [0; 512];
static mut TSS: Tss = Tss {
    r0: 0, rsp0: 0, rsp1: 0, rsp2: 0, r1: 0, ist: [0; 7], r2: 0, r3: 0, iomap: 104,
};
static mut CAPS: [Slot; SLOTS] = [common::EMPTY_SLOT; SLOTS];

const MAX_SAMPLES: usize = 256 * 1024;
static mut SAMPLES: [u32; MAX_SAMPLES] = [0; MAX_SAMPLES];
static mut SAMPLES2: [u32; MAX_SAMPLES] = [0; MAX_SAMPLES];
static mut SCRATCH: [i64; MAX_SAMPLES / 2] = [0; MAX_SAMPLES / 2];
static mut REPORT: [u8; 64 * 1024] = [0; 64 * 1024];
static BUFS_TAKEN: AtomicBool = AtomicBool::new(false);

#[repr(C, packed)]
struct Tss {
    r0: u32,
    rsp0: u64,
    rsp1: u64,
    rsp2: u64,
    r1: u64,
    ist: [u64; 7],
    r2: u64,
    r3: u16,
    iomap: u16,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
struct DescPtr {
    limit: u16,
    base: u64,
}

// Read by the assembly in probe_hw_traps.rs.
#[unsafe(no_mangle)]
static mut probe_user_rsp: u64 = 0;
#[unsafe(no_mangle)]
static mut probe_kstack_top: u64 = 0;
#[unsafe(no_mangle)]
static mut probe_kernel_rsp: u64 = 0;
#[unsafe(no_mangle)]
static mut probe_cur: u64 = 0;
#[unsafe(no_mangle)]
static mut probe_thread_rip: [u64; 2] = [0; 2];
#[unsafe(no_mangle)]
static mut probe_thread_rsp: [u64; 2] = [0; 2];
#[unsafe(no_mangle)]
static mut probe_thread_cr3: [u64; 2] = [0; 2];
#[unsafe(no_mangle)]
static mut probe_thread_regs: [u64; 12] = [0; 12];

const USER_BASE: u64 = 1 << 39; // PML4 slot 1
const USER_STACK_A: u64 = USER_BASE + 0x5000;
const USER_STACK_B: u64 = USER_BASE + 0x9000;
const USER_DATA: u64 = USER_BASE + 0x10000;

const P: u64 = 1;
const RW: u64 = 2;
const US: u64 = 4;
const PS: u64 = 0x80;
const G: u64 = 0x100;

const KCODE: u16 = 0x08;
const KDATA: u16 = 0x10;
const TSS_SEL: u16 = 0x30;

unsafe extern "sysv64" {
    fn probe_syscall_entry();
    fn probe_int80();
    fn probe_enter_user(mode: u64, n: u64, out: u64, rip: u64, rsp: u64) -> u64;
    static probe_exc_table: [u64; 32];
    static probe_user_start: u8;
    static probe_user_b: u8;
    static probe_user_end: u8;
}

// ----------------------------------------------------------------------
// Small hardware helpers
// ----------------------------------------------------------------------

pub fn cpuid(leaf: u32, sub: u32) -> (u32, u32, u32, u32) {
    #[allow(unused_unsafe)]
    let r = unsafe { core::arch::x86_64::__cpuid_count(leaf, sub) };
    (r.eax, r.ebx, r.ecx, r.edx)
}

// RDTSC is not serializing and can run out of order with the instructions
// around it (AMD64 APM vol. 2, rev. 3.38, section 13.2.4, p. 408). LFENCE
// orders it where LFENCE is dispatch serializing, which the report shows
// (CPUID Fn8000_0021 EAX bit 2; section 7.6.4, p. 207). Without `nomem`, each
// read is also a compiler barrier for memory accesses.

/// Closes a timed interval: earlier instructions finish before the read.
/// Also used for deadlines.
#[inline(always)]
pub fn tsc() -> u64 {
    let (lo, hi): (u32, u32);
    unsafe { asm!("lfence", "rdtsc", out("eax") lo, out("edx") hi, options(nostack)) };
    ((hi as u64) << 32) | lo as u64
}

/// Opens a timed interval: earlier instructions finish before the read,
/// and later ones wait for it.
#[inline(always)]
pub fn tsc_start() -> u64 {
    let (lo, hi): (u32, u32);
    unsafe { asm!("lfence", "rdtsc", "lfence", out("eax") lo, out("edx") hi, options(nostack)) };
    ((hi as u64) << 32) | lo as u64
}

pub struct Tsc;
impl common::Clock for Tsc {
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
pub fn lfence_always_serializing() -> Option<bool> {
    if cpuid(0x8000_0000, 0).0 < 0x8000_0021 {
        return None;
    }
    Some(cpuid(0x8000_0021, 0).0 & (1 << 2) != 0)
}

unsafe fn rdmsr(msr: u32) -> u64 {
    let (lo, hi): (u32, u32);
    unsafe { asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack)) };
    ((hi as u64) << 32) | lo as u64
}

unsafe fn wrmsr(msr: u32, v: u64) {
    unsafe { asm!("wrmsr", in("ecx") msr, in("eax") v as u32, in("edx") (v >> 32) as u32, options(nostack)) };
}

unsafe fn read_cr(n: u8) -> u64 {
    let v: u64;
    unsafe {
        match n {
            3 => asm!("mov {}, cr3", out(reg) v, options(nomem, nostack)),
            4 => asm!("mov {}, cr4", out(reg) v, options(nomem, nostack)),
            _ => asm!("mov {}, cr0", out(reg) v, options(nomem, nostack)),
        }
    }
    v
}

unsafe fn write_cr3(v: u64) {
    unsafe { asm!("mov cr3, {}", in(reg) v, options(nostack)) };
}

unsafe fn write_cr4(v: u64) {
    unsafe { asm!("mov cr4, {}", in(reg) v, options(nostack)) };
}

const EFER: u32 = 0xC000_0080;
const STAR: u32 = 0xC000_0081;
const LSTAR: u32 = 0xC000_0082;
const SFMASK: u32 = 0xC000_0084;
const CR4_PGE: u64 = 1 << 7;
const CR4_PCIDE: u64 = 1 << 17;
const CR4_SMEP: u64 = 1 << 20;
const CR4_SMAP: u64 = 1 << 21;

/// Serial port COM1, used only in a virtual machine and for crashes.
pub struct Com1;
impl Write for Com1 {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &c in s.as_bytes() {
            let mut spins = 0u32;
            loop {
                let lsr: u8;
                unsafe { asm!("in al, dx", out("al") lsr, in("dx") 0x3FDu16, options(nomem, nostack)) };
                if lsr & 0x20 != 0 || spins > 100_000 {
                    break;
                }
                spins += 1;
            }
            unsafe { asm!("out dx, al", in("dx") 0x3F8u16, in("al") c, options(nomem, nostack)) };
        }
        Ok(())
    }
}

/// A short name built with `write!`.
pub struct Name {
    buf: [u8; 64],
    len: usize,
}
impl Name {
    pub fn new() -> Self {
        Name { buf: [0; 64], len: 0 }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("?")
    }
}
impl Write for Name {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

pub fn as_str(b: &[u8]) -> &str {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    core::str::from_utf8(&b[..end]).unwrap_or("?").trim()
}

// ----------------------------------------------------------------------
// The probe
// ----------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct Info {
    pub brand: [u8; 48],
    pub hv_vendor: [u8; 12],
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    pub hypervisor: bool,
    pub invariant_tsc: bool,
    pub rdtscp: bool,
    pub pcid: bool,
    pub invpcid: bool,
    pub pge: bool,
    pub pdpe1gb: bool,
    pub lfence_serializing: Option<bool>,
    pub tsc_hz: u64,
    pub tsc_spread: u64,
    pub cpus: usize,
}

#[derive(Clone, Copy)]
pub struct Target {
    pub number: usize,
    pub relation: &'static str,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pcid {
    Off,
    NoFlush,
    Flush,
}
impl Pcid {
    pub fn name(self) -> &'static str {
        match self {
            Pcid::Off => "off",
            Pcid::NoFlush => "on, switches keep the TLB (CR3 bit 63 set)",
            Pcid::Flush => "on, switches flush the new PCID (CR3 bit 63 clear)",
        }
    }
}

#[derive(Clone, Copy)]
pub enum UserMode {
    Paired = 0,
    Empty = 1,
    Int80 = 2,
    Switch = 3,
    PairedBlock = 4,
    SwitchBlock = 5,
    EmptyBlock = 6,
    Int80Block = 7,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Space {
    /// Both user threads in address space A; a switch leaves CR3 alone.
    One,
    /// Thread A in space A, thread B in space B; a switch loads CR3.
    Two,
}

pub struct Bufs {
    pub s: &'static mut [u32],
    pub s2: &'static mut [u32],
    pub scratch: &'static mut [i64],
}

#[derive(Default)]
struct Saved {
    gdtr: DescPtr,
    idtr: DescPtr,
    cs: u16,
    ss: u16,
    ds: u16,
    es: u16,
    fs: u16,
    gs: u16,
    /// The firmware's task register selector; 0 if it had none.
    tr: u16,
    cr3: u64,
    cr4: u64,
    efer: u64,
    star: u64,
    lstar: u64,
    sfmask: u64,
    rflags: u64,
    /// `DE_CFG` before the probe set its LFENCE bit; `None` if unchanged.
    de_cfg: Option<u64>,
}

pub struct Probe {
    pub info: Info,
    image: *mut c_void,
    st: *mut SystemTable,
    report_len: usize,
    saved: Saved,
    pcid: Pcid,
    owned: bool,
}

impl Write for Probe {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let buf = unsafe { &mut *(&raw mut REPORT) };
        let n = s.len().min(buf.len() - self.report_len);
        buf[self.report_len..self.report_len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.report_len += n;
        if self.info.hypervisor {
            for part in s.split_inclusive('\n') {
                let _ = Com1.write_str(part);
                if part.ends_with('\n') {
                    let _ = Com1.write_str("\r");
                }
            }
        }
        Ok(())
    }
}

fn bs(st: *mut SystemTable) -> &'static BootServices {
    unsafe { &*(*st).boot }
}

/// A firmware call that failed, with the status it returned (0 if the
/// failure was not a firmware status, such as a timeout).
pub struct FwError {
    pub what: &'static str,
    pub status: usize,
}

impl fmt::Display for FwError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.status == 0 {
            write!(f, "{}", self.what)
        } else {
            write!(f, "{} (EFI status {:#x})", self.what, self.status)
        }
    }
}

/// The empty interval: the start read, then the end read.
pub fn timer_pairs(out: &mut [u32]) {
    for o in out.iter_mut() {
        let t0 = tsc_start();
        let t1 = tsc();
        *o = (t1 - t0) as u32;
    }
}

// ----------------------------------------------------------------------
// Entry
// ----------------------------------------------------------------------

fn take_bufs() -> Bufs {
    assert!(!BUFS_TAKEN.swap(true, Ordering::SeqCst));
    unsafe {
        Bufs {
            s: &mut *(&raw mut SAMPLES),
            s2: &mut *(&raw mut SAMPLES2),
            scratch: &mut *(&raw mut SCRATCH),
        }
    }
}

#[unsafe(export_name = "efi_main")]
pub extern "efiapi" fn efi_main(image: *mut c_void, st: *mut SystemTable) -> usize {
    let mut p = Probe::new(image, st);
    let mut b = take_bufs();
    super::report_header(&mut p);
    // A run is complete only if every series ran and the firmware got the
    // CPU back as it was.
    let mut complete = super::cross_core(&mut p, &mut b);
    match p.take() {
        Ok(()) => {
            super::measure(&mut p, &mut b);
            let h = p.release();
            if h.ok() {
                let _ = writeln!(p, "\nhandover: {}", h);
            } else {
                complete = false;
                let _ = writeln!(p, "\nhandover failed: {}", h);
            }
        }
        Err(e) => {
            complete = false;
            let _ = writeln!(p, "probe did not take the CPU: {}", e);
        }
    }
    if complete {
        let _ = writeln!(p, "\n== done ==");
    } else {
        let _ = writeln!(p, "\n== incomplete: see the errors above ==");
    }
    p.finish();
    if p.info.hypervisor {
        // QEMU's isa-debug-exit turns these into exit codes 33 and 35.
        halt(if complete { 0x10 } else { 0x11 });
    }
    if complete { 0 } else { 0x8000_0000_0000_0015 } // EFI_ABORTED
}
