//! Hardware half of the boundary probe: everything that needs `unsafe`:
//! firmware calls, descriptor tables, page tables, model-specific
//! registers, the system-call entry, user mode and the second core.
//! `probe.rs` includes it as `mod hw`; it is the one module of the probe
//! allowed to use `unsafe`.

use super::common::{self, Slot, SLOTS};
use core::arch::{asm, global_asm};
use core::ffi::c_void;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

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
    _events: [usize; 8], // SetTimer .. UninstallProtocolInterface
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

// Read by the assembly below.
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

// ----------------------------------------------------------------------
// Assembly: system-call entry, interrupt and exception stubs, user code
// ----------------------------------------------------------------------

global_asm!(
    r#"
.text
.p2align 4
.globl probe_syscall_entry
probe_syscall_entry:
mov qword ptr [rip + probe_user_rsp], rsp
mov rsp, qword ptr [rip + probe_kstack_top]
cmp rax, 2
je 2f
cmp rax, 3
je 3f
push rcx
push r11
mov rdx, rax
call probe_syscall_dispatch
pop r11
pop rcx
mov rsp, qword ptr [rip + probe_user_rsp]
.byte 0x48, 0x0f, 0x07          # sysretq
2:  # call 2: switch to the other user thread, saving callee-saved registers
mov rdx, qword ptr [rip + probe_cur]
lea r8, [rip + probe_thread_rip]
lea r9, [rip + probe_thread_rsp]
lea r10, [rip + probe_thread_regs]
mov qword ptr [r8 + rdx*8], rcx
mov rax, qword ptr [rip + probe_user_rsp]
mov qword ptr [r9 + rdx*8], rax
imul rax, rdx, 48
mov qword ptr [r10 + rax], rbx
mov qword ptr [r10 + rax + 8], rbp
mov qword ptr [r10 + rax + 16], r12
mov qword ptr [r10 + rax + 24], r13
mov qword ptr [r10 + rax + 32], r14
mov qword ptr [r10 + rax + 40], r15
xor rdx, 1
mov qword ptr [rip + probe_cur], rdx
imul rax, rdx, 48
mov rbx, qword ptr [r10 + rax]
mov rbp, qword ptr [r10 + rax + 8]
mov r12, qword ptr [r10 + rax + 16]
mov r13, qword ptr [r10 + rax + 24]
mov r14, qword ptr [r10 + rax + 32]
mov r15, qword ptr [r10 + rax + 40]
lea r10, [rip + probe_thread_cr3]
mov rax, qword ptr [r10 + rdx*8]
test rax, rax
jz 4f
mov cr3, rax
4:  mov rcx, qword ptr [r8 + rdx*8]
mov rsp, qword ptr [r9 + rdx*8]
xor eax, eax
.byte 0x48, 0x0f, 0x07          # sysretq
3:  # call 3: leave user mode, return from probe_enter_user
mov rsp, qword ptr [rip + probe_kernel_rsp]
pop r15
pop r14
pop r13
pop r12
pop rbp
pop rbx
xor eax, eax
ret

# probe_enter_user(mode, n, out, rip, rsp), System V arguments
.p2align 4
.globl probe_enter_user
probe_enter_user:
push rbx
push rbp
push r12
push r13
push r14
push r15
mov qword ptr [rip + probe_kernel_rsp], rsp
mov rsp, r8
mov r11, 2                      # RFLAGS: interrupts stay off
.byte 0x48, 0x0f, 0x07          # sysretq to rcx

.p2align 4
.globl probe_int80
probe_int80:
iretq

.p2align 4
.globl probe_exc_common
probe_exc_common:
mov rdi, rsp
and rsp, -16
call probe_exception
ud2

.irp v, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
.p2align 4
probe_exc_\v:
push \v
jmp probe_exc_common
.endr

.p2align 3
.globl probe_exc_table
probe_exc_table:
.irp v, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
.quad probe_exc_\v
.endr

# User code. Copied into one page and run at USER_BASE, so it must be
# position independent and must not reach outside start..end.
# Entry (thread A): rdi = mode, rsi = samples, rdx = sample buffer.
# System call ABI: rax = call, rdi/rsi = arguments; the kernel may
# clobber rax, rcx, rdx, rsi, rdi, r8-r11 and keeps the rest.
.p2align 12
.globl probe_user_start
probe_user_start:
mov r12, rdi
mov r13, rsi
mov r14, rdx
xor r15d, r15d
xor ebp, ebp
sub rsp, 16
20:
cmp r15, r13
jae 29f
lfence
rdtsc
shl rdx, 32
or rax, rdx
mov rbx, rax
cmp r12, 1
je 28f
cmp r12, 2
je 22f
cmp r12, 3
je 23f
cmp r12, 4
je 24f
cmp r12, 5
je 25f
cmp r12, 6
je 26f
cmp r12, 7
je 27f
# mode 0: one system call; call 0 and call 1 alternate
mov eax, ebp
mov edi, 5
mov esi, 3
syscall
xor ebp, 1
jmp 28f
22: # mode 2: software interrupt
int 0x80
jmp 28f
23: # mode 3: switch to thread B and back
mov eax, 2
syscall
jmp 28f
24: # mode 4: block of 64 system calls; the call alternates per block
mov qword ptr [rsp], 64
40: mov eax, ebp
mov edi, 5
mov esi, 3
syscall
dec qword ptr [rsp]
jnz 40b
xor ebp, 1
jmp 28f
25: # mode 5: block of 64 switch round trips
mov qword ptr [rsp], 64
41: mov eax, 2
syscall
dec qword ptr [rsp]
jnz 41b
jmp 28f
26: # mode 6: empty block of 64
mov qword ptr [rsp], 64
42: dec qword ptr [rsp]
jnz 42b
jmp 28f
27: # mode 7: block of 64 software interrupts
mov qword ptr [rsp], 64
43: int 0x80
dec qword ptr [rsp]
jnz 43b
28: # mode 1 lands here directly
lfence
rdtsc
shl rdx, 32
or rax, rdx
sub rax, rbx
mov dword ptr [r14 + r15*4], eax
inc r15
jmp 20b
29:
mov eax, 3
syscall
ud2
.globl probe_user_b
probe_user_b:
mov eax, 2
syscall
jmp probe_user_b
.globl probe_user_end
probe_user_end:
nop
"#
);

unsafe extern "sysv64" {
    fn probe_syscall_entry();
    fn probe_int80();
    fn probe_enter_user(mode: u64, n: u64, out: u64, rip: u64, rsp: u64) -> u64;
    static probe_exc_table: [u64; 32];
    static probe_user_start: u8;
    static probe_user_b: u8;
    static probe_user_end: u8;
}

#[unsafe(no_mangle)]
extern "sysv64" fn probe_syscall_dispatch(a0: u64, a1: u64, nr: u64) -> u64 {
    let table = unsafe { &*(&raw const CAPS) };
    common::syscall_body(table, nr, a0, a1)
}

#[unsafe(no_mangle)]
extern "sysv64" fn probe_exception(frame: *const u64) -> ! {
    let f = |i: usize| unsafe { frame.add(i).read() };
    let v = f(0);
    let has_err = matches!(v, 8 | 10 | 11 | 12 | 13 | 14 | 17 | 21 | 29 | 30);
    let (err, rip) = if has_err { (f(1), f(2)) } else { (0, f(1)) };
    let cr2: u64;
    unsafe { asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack)) };
    let _ = writeln!(Com1, "\r\nEXCEPTION vector {} error {:#x} rip {:#x} cr2 {:#x}\r", v, err, rip, cr2);
    halt(3)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Com1, "\r\nPANIC: {}\r", info);
    halt(4)
}

fn halt(code: u8) -> ! {
    if cpuid(1, 0).2 & (1 << 31) != 0 {
        // QEMU's isa-debug-exit device, present only when configured.
        unsafe { asm!("out dx, al", in("dx") 0xf4u16, in("al") code, options(nomem, nostack)) };
    }
    loop {
        unsafe { asm!("cli; hlt", options(nomem, nostack)) };
    }
}

// ----------------------------------------------------------------------
// Small hardware helpers
// ----------------------------------------------------------------------

pub fn cpuid(leaf: u32, sub: u32) -> (u32, u32, u32, u32) {
    #[allow(unused_unsafe)]
    let r = unsafe { core::arch::x86_64::__cpuid_count(leaf, sub) };
    (r.eax, r.ebx, r.ecx, r.edx)
}

#[inline(always)]
pub fn tsc() -> u64 {
    let (lo, hi): (u32, u32);
    unsafe { asm!("lfence", "rdtsc", out("eax") lo, out("edx") hi, options(nomem, nostack)) };
    ((hi as u64) << 32) | lo as u64
}

pub struct Tsc;
impl common::Clock for Tsc {
    #[inline(always)]
    fn now() -> u64 {
        tsc()
    }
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
    cr3: u64,
    cr4: u64,
    efer: u64,
    star: u64,
    lstar: u64,
    sfmask: u64,
    rflags: u64,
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

impl Probe {
    fn new(image: *mut c_void, st: *mut SystemTable) -> Probe {
        let b = bs(st);
        (b.set_watchdog_timer)(0, 0, 0, core::ptr::null());

        let mut brand = [0u8; 48];
        for (k, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004].iter().enumerate() {
            let (a, bb, c, d) = cpuid(*leaf, 0);
            for (j, w) in [a, bb, c, d].iter().enumerate() {
                brand[k * 16 + j * 4..k * 16 + j * 4 + 4].copy_from_slice(&w.to_le_bytes());
            }
        }
        let (eax1, _, ecx1, edx1) = cpuid(1, 0);
        let base_family = (eax1 >> 8) & 0xF;
        let family = if base_family == 0xF { base_family + ((eax1 >> 20) & 0xFF) } else { base_family };
        let model = ((eax1 >> 4) & 0xF) | (((eax1 >> 16) & 0xF) << 4);
        let hypervisor = ecx1 & (1 << 31) != 0;
        let mut hv_vendor = [0u8; 12];
        if hypervisor {
            let (_, b1, c1, d1) = cpuid(0x4000_0000, 0);
            hv_vendor[0..4].copy_from_slice(&b1.to_le_bytes());
            hv_vendor[4..8].copy_from_slice(&c1.to_le_bytes());
            hv_vendor[8..12].copy_from_slice(&d1.to_le_bytes());
        }
        let (_, ebx7, _, _) = cpuid(7, 0);
        let (_, _, _, edx81) = cpuid(0x8000_0001, 0);
        let (_, _, _, edx87) = cpuid(0x8000_0007, 0);

        // TSC frequency: three 100 ms firmware stalls.
        let mut hz = [0u64; 3];
        for h in hz.iter_mut() {
            let t0 = tsc();
            (b.stall)(100_000);
            *h = (tsc() - t0) * 10;
        }
        hz.sort_unstable();

        // Capability space, filled at run time.
        let caps = unsafe { &mut *(&raw mut CAPS) };
        common::fill_table(caps, tsc());

        let mut p = Probe {
            info: Info {
                brand,
                hv_vendor,
                family,
                model,
                stepping: eax1 & 0xF,
                hypervisor,
                invariant_tsc: edx87 & (1 << 8) != 0,
                rdtscp: edx81 & (1 << 27) != 0,
                pcid: ecx1 & (1 << 17) != 0,
                invpcid: ebx7 & (1 << 10) != 0,
                pge: edx1 & (1 << 13) != 0,
                pdpe1gb: edx81 & (1 << 26) != 0,
                tsc_hz: hz[1],
                tsc_spread: hz[2] - hz[0],
                cpus: 1,
            },
            image,
            st,
            report_len: 0,
            saved: Saved::default(),
            pcid: Pcid::Off,
            owned: false,
        };
        if let Some(mp) = p.mp() {
            let (mut n, mut enabled) = (0usize, 0usize);
            if (mp.get_number_of_processors)(mp, &mut n, &mut enabled) == 0 {
                p.info.cpus = n;
            }
        }
        p
    }

    pub fn caps(&self) -> &'static [Slot] {
        unsafe { &*(&raw const CAPS) }
    }

    fn mp(&self) -> Option<&'static mut MpServices> {
        if self.owned {
            return None;
        }
        let mut ptr: *mut c_void = core::ptr::null_mut();
        let s = (bs(self.st).locate_protocol)(&MP_SERVICES_GUID, core::ptr::null_mut(), &mut ptr);
        if s != 0 || ptr.is_null() { None } else { Some(unsafe { &mut *(ptr as *mut MpServices) }) }
    }

    /// One sibling thread of the boot processor's core and one other
    /// core, as the firmware reports them.
    pub fn ap_targets(&self) -> [Option<Target>; 2] {
        let mut out = [None, None];
        let Some(mp) = self.mp() else { return out };
        let mut me = 0usize;
        if (mp.who_am_i)(mp, &mut me) != 0 {
            return out;
        }
        let mut info: ProcessorInfo = unsafe { core::mem::zeroed() };
        if (mp.get_processor_info)(mp, me, &mut info) != 0 {
            return out;
        }
        let (pkg, core) = (info.package, info.core);
        for n in 0..self.info.cpus {
            if n == me {
                continue;
            }
            let mut i: ProcessorInfo = unsafe { core::mem::zeroed() };
            if (mp.get_processor_info)(mp, n, &mut i) != 0 || i.status & 0x2 == 0 {
                continue; // not enabled
            }
            let same_core = i.package == pkg && i.core == core;
            if same_core && out[0].is_none() {
                out[0] = Some(Target { number: n, relation: "same core, other SMT thread" });
            }
            if !same_core && out[1].is_none() {
                out[1] = Some(Target { number: n, relation: "other core" });
            }
        }
        out
    }

    /// Round trips of one cache line between this processor and `cpu`,
    /// `per` round trips per sample.
    pub fn pingpong(&mut self, cpu: usize, out: &mut [u32], per: usize) -> Result<(), &'static str> {
        let Some(mp) = self.mp() else { return Err("no MP services") };
        let mut event: *mut c_void = core::ptr::null_mut();
        if (bs(self.st).create_event)(0, 8, core::ptr::null_mut(), core::ptr::null_mut(), &mut event) != 0 {
            return Err("CreateEvent failed");
        }
        PING.0.store(0, Ordering::SeqCst);
        PONG.0.store(0, Ordering::SeqCst);
        AP_STOP.store(false, Ordering::SeqCst);
        AP_STARTED.store(false, Ordering::SeqCst);
        AP_DONE.store(false, Ordering::SeqCst);
        let s = (mp.startup_this_ap)(
            mp,
            ap_main,
            cpu,
            event,
            0,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        if s != 0 {
            return Err("StartupThisAP failed");
        }
        let deadline = tsc() + self.info.tsc_hz;
        while !AP_STARTED.load(Ordering::Acquire) {
            if tsc() > deadline {
                AP_STOP.store(true, Ordering::SeqCst);
                return Err("processor did not start within 1 s");
            }
        }
        let flags = interrupts_off();
        let mut seq = 0u64;
        for o in out.iter_mut() {
            let t0 = tsc();
            for _ in 0..per {
                seq += 1;
                PING.0.store(seq, Ordering::Release);
                while PONG.0.load(Ordering::Acquire) != seq {}
            }
            *o = (tsc() - t0) as u32;
        }
        interrupts_restore(flags);
        AP_STOP.store(true, Ordering::SeqCst);
        let deadline = tsc() + self.info.tsc_hz;
        while !AP_DONE.load(Ordering::Acquire) && tsc() < deadline {}
        Ok(())
    }

    /// Takes the CPU from the firmware: own GDT, TSS, IDT, page tables
    /// and system-call registers. Interrupts stay off until `release`.
    fn take(&mut self) -> Result<(), &'static str> {
        // Everything the probe touches must lie in the identity map.
        let limit = if self.info.pdpe1gb { 512u64 << 30 } else { 4u64 << 30 };
        let rsp: u64;
        unsafe { asm!("mov {}, rsp", out(reg) rsp, options(nomem, nostack)) };
        let image = (&raw const REPORT) as u64;
        if rsp >= limit || image >= limit {
            return Err("stack or image outside the identity map");
        }
        let code = {
            let start = &raw const probe_user_start as u64;
            let end = &raw const probe_user_end as u64;
            (start, end - start, &raw const probe_user_b as u64 - start)
        };
        if code.1 > 4096 {
            return Err("user code larger than one page");
        }
        unsafe {
            let s = &mut self.saved;
            s.rflags = interrupts_off();
            asm!("sgdt [{}]", in(reg) &raw mut s.gdtr, options(nostack));
            asm!("sidt [{}]", in(reg) &raw mut s.idtr, options(nostack));
            asm!("mov {0:x}, cs", out(reg) s.cs, options(nomem, nostack));
            asm!("mov {0:x}, ss", out(reg) s.ss, options(nomem, nostack));
            asm!("mov {0:x}, ds", out(reg) s.ds, options(nomem, nostack));
            asm!("mov {0:x}, es", out(reg) s.es, options(nomem, nostack));
            asm!("mov {0:x}, fs", out(reg) s.fs, options(nomem, nostack));
            asm!("mov {0:x}, gs", out(reg) s.gs, options(nomem, nostack));
            s.cr3 = read_cr(3);
            s.cr4 = read_cr(4);
            s.efer = rdmsr(EFER);
            s.star = rdmsr(STAR);
            s.lstar = rdmsr(LSTAR);
            s.sfmask = rdmsr(SFMASK);

            // Kernel stack for system calls and interrupts.
            let ktop = (&raw mut KSTACK) as u64 + 4 * 4096;
            probe_kstack_top = ktop;

            // TSS and GDT.
            let tss = &raw mut TSS;
            (*tss).rsp0 = ktop;
            let tb = tss as u64;
            let tl = (core::mem::size_of::<Tss>() - 1) as u64;
            let gdt = &mut *(&raw mut GDT);
            gdt[0] = 0;
            gdt[1] = 0x00AF_9A00_0000_FFFF; // 0x08 kernel code, 64-bit
            gdt[2] = 0x00CF_9200_0000_FFFF; // 0x10 kernel data
            gdt[3] = 0x00CF_FA00_0000_FFFF; // 0x18 user code, 32-bit (unused; SYSRET layout)
            gdt[4] = 0x00CF_F200_0000_FFFF; // 0x20 user data
            gdt[5] = 0x00AF_FA00_0000_FFFF; // 0x28 user code, 64-bit
            gdt[6] = (tl & 0xFFFF)
                | ((tb & 0xFF_FFFF) << 16)
                | (0x89 << 40)
                | (((tl >> 16) & 0xF) << 48)
                | (((tb >> 24) & 0xFF) << 56);
            gdt[7] = tb >> 32;
            let gdtr = DescPtr { limit: (8 * 8 - 1) as u16, base: gdt.as_ptr() as u64 };
            asm!("lgdt [{}]", in(reg) &gdtr, options(nostack));
            load_segments(KCODE, KDATA, KDATA);
            asm!("ltr {0:x}", in(reg) TSS_SEL, options(nostack));

            // IDT: exceptions and one software interrupt reachable from ring 3.
            let idt = &mut *(&raw mut IDT);
            let table = &*(&raw const probe_exc_table);
            for (v, &h) in table.iter().enumerate() {
                set_gate(idt, v, h, 0x8E);
            }
            set_gate(idt, 0x80, probe_int80 as *const () as u64, 0xEE);
            let idtr = DescPtr { limit: (256 * 16 - 1) as u16, base: idt.as_ptr() as u64 };
            asm!("lidt [{}]", in(reg) &idtr, options(nostack));

            // Page tables: identity map for the kernel, two user spaces.
            build_page_tables(self.info.pge, self.info.pdpe1gb);
            let ucode = &mut *(&raw mut UCODE);
            let src = core::slice::from_raw_parts(code.0 as *const u8, code.1 as usize);
            let dst = core::slice::from_raw_parts_mut(ucode.0.as_mut_ptr() as *mut u8, 4096);
            dst[..src.len()].copy_from_slice(src);
            probe_thread_rip = [USER_BASE, USER_BASE + code.2];

            let mut cr4 = s.cr4 & !(CR4_SMAP | CR4_SMEP | CR4_PCIDE);
            if self.info.pge {
                cr4 |= CR4_PGE;
            }
            write_cr4(cr4);
            write_cr3(pml4(0));

            // SYSCALL/SYSRET: kernel CS 0x08 (SS 0x10); user SS 0x23, CS 0x2B.
            wrmsr(EFER, s.efer | 1);
            wrmsr(STAR, (0x1Bu64 << 48) | ((KCODE as u64) << 32));
            wrmsr(LSTAR, probe_syscall_entry as *const () as u64);
            wrmsr(SFMASK, 0x4700); // TF, IF, DF, NT
        }
        self.pcid = Pcid::Off;
        self.owned = true;
        Ok(())
    }

    /// Gives the CPU back to the firmware.
    fn release(&mut self) {
        if !self.owned {
            return;
        }
        unsafe {
            let s = &self.saved;
            write_cr3(pml4(0));
            write_cr4(s.cr4);
            write_cr3(s.cr3);
            wrmsr(STAR, s.star);
            wrmsr(LSTAR, s.lstar);
            wrmsr(SFMASK, s.sfmask);
            wrmsr(EFER, s.efer);
            asm!("lgdt [{}]", in(reg) &raw const s.gdtr, options(nostack));
            load_segments(s.cs, s.ss, s.ds);
            asm!("mov es, {0:x}", "mov fs, {1:x}", "mov gs, {2:x}",
                 in(reg) s.es, in(reg) s.fs, in(reg) s.gs, options(nostack));
            asm!("lidt [{}]", in(reg) &raw const s.idtr, options(nostack));
            interrupts_restore(s.rflags);
        }
        self.owned = false;
    }

    fn cr3_value(&self, space: usize) -> u64 {
        match self.pcid {
            Pcid::Off => pml4(space),
            Pcid::NoFlush => pml4(space) | (space as u64 + 1) | (1 << 63),
            Pcid::Flush => pml4(space) | (space as u64 + 1),
        }
    }

    pub fn set_pcid(&mut self, mode: Pcid) -> bool {
        if mode != Pcid::Off && !self.info.pcid {
            return false;
        }
        unsafe {
            write_cr3(pml4(0));
            let cr4 = read_cr(4);
            write_cr4(if mode == Pcid::Off { cr4 & !CR4_PCIDE } else { cr4 | CR4_PCIDE });
        }
        self.pcid = mode;
        true
    }

    /// Ring 0. Per sample, `per` times: optionally load the other
    /// space's CR3, then read one word in each of `touch` user pages.
    pub fn cr3_switch(&mut self, out: &mut [u32], touch: usize, switch: bool, per: usize) {
        let vals = [self.cr3_value(0), self.cr3_value(1)];
        let mut cur = 0usize;
        unsafe { write_cr3(vals[0]) };
        let mut sink = 0u64;
        for o in out.iter_mut() {
            let t0 = tsc();
            for _ in 0..per {
                if switch {
                    cur ^= 1;
                    unsafe { write_cr3(vals[cur]) };
                }
                for j in 0..touch {
                    let a = USER_DATA + (j as u64) * 4096 + ((j as u64) % 64) * 64;
                    sink = sink.wrapping_add(unsafe { (a as *const u64).read_volatile() });
                }
            }
            *o = (tsc() - t0) as u32;
        }
        core::hint::black_box(sink);
        unsafe { write_cr3(pml4(0)) };
    }

    /// Runs the user program in `mode` for `out.len()` samples.
    pub fn user_run(&mut self, mode: UserMode, space: Space, out: &mut [u32]) {
        let n = out.len().min(MAX_SAMPLES);
        unsafe {
            probe_cur = 0;
            probe_thread_rsp = [USER_STACK_A, USER_STACK_B];
            probe_thread_regs = [0; 12];
            probe_thread_cr3 = match space {
                Space::One => [0, 0],
                Space::Two => [self.cr3_value(0), self.cr3_value(1)],
            };
            write_cr3(if space == Space::Two { self.cr3_value(0) } else { pml4(0) });
            probe_enter_user(mode as u64, n as u64, USER_DATA, USER_BASE, USER_STACK_A);
            write_cr3(pml4(0));
            let data = &*((&raw const UDATA) as *const [u32; 256 * 1024]);
            out[..n].copy_from_slice(&data[..n]);
        }
    }

    fn finish(&mut self) {
        let report = unsafe { &(&*(&raw const REPORT))[..self.report_len] };
        if !self.info.hypervisor {
            self.console(report);
        }
        let note = match self.save_file(report) {
            Ok(()) => "report written to \\boundary-probe.txt on the boot volume\n",
            Err(e) => e,
        };
        let _ = self.write_str(note);
        if !self.info.hypervisor {
            self.console(note.as_bytes());
        }
    }

    fn console(&self, text: &[u8]) {
        let out = unsafe { (*self.st).con_out };
        let mut buf = [0u16; 129];
        let mut k = 0;
        for &c in text {
            if c == b'\n' {
                buf[k] = b'\r' as u16;
                k += 1;
            }
            buf[k] = c as u16;
            k += 1;
            if k >= 126 {
                buf[k] = 0;
                unsafe { ((*out).output_string)(out, buf.as_ptr()) };
                k = 0;
            }
        }
        buf[k] = 0;
        unsafe { ((*out).output_string)(out, buf.as_ptr()) };
    }

    fn save_file(&self, text: &[u8]) -> Result<(), &'static str> {
        let b = bs(self.st);
        let mut li: *mut c_void = core::ptr::null_mut();
        if (b.handle_protocol)(self.image, &LOADED_IMAGE_GUID, &mut li) != 0 {
            return Err("no loaded-image protocol; report not saved\n");
        }
        let dev = unsafe { (*(li as *mut LoadedImage)).device };
        let mut fs: *mut c_void = core::ptr::null_mut();
        if (b.handle_protocol)(dev, &SIMPLE_FS_GUID, &mut fs) != 0 {
            return Err("boot device has no file system; report not saved\n");
        }
        let fs = fs as *mut SimpleFs;
        let mut root: *mut File = core::ptr::null_mut();
        if unsafe { ((*fs).open_volume)(fs, &mut root) } != 0 {
            return Err("cannot open boot volume; report not saved\n");
        }
        let mut name = [0u16; 24];
        for (i, c) in "\\boundary-probe.txt".bytes().enumerate() {
            name[i] = c as u16;
        }
        unsafe {
            let mut f: *mut File = core::ptr::null_mut();
            if ((*root).open)(root, &mut f, name.as_ptr(), 3, 0) == 0 {
                ((*f).delete)(f);
            }
            let create = 0x8000_0000_0000_0003u64;
            if ((*root).open)(root, &mut f, name.as_ptr(), create, 0) != 0 {
                ((*root).close)(root);
                return Err("boot volume is read-only; report only on the serial port\n");
            }
            let mut len = text.len();
            let w = ((*f).write)(f, &mut len, text.as_ptr());
            ((*f).close)(f);
            ((*root).close)(root);
            if w != 0 {
                return Err("writing the report failed\n");
            }
        }
        Ok(())
    }
}

fn pml4(space: usize) -> u64 {
    unsafe { (&raw const PML4[space]) as u64 }
}

unsafe fn set_gate(idt: &mut [u64; 512], v: usize, h: u64, attr: u64) {
    idt[2 * v] = (h & 0xFFFF) | ((KCODE as u64) << 16) | (attr << 40) | (((h >> 16) & 0xFFFF) << 48);
    idt[2 * v + 1] = h >> 32;
}

unsafe fn load_segments(cs: u16, ss: u16, ds: u16) {
    unsafe {
        asm!(
            "push {cs}",
            "lea {tmp}, [rip + 2f]",
            "push {tmp}",
            ".byte 0x48, 0xCB", // retfq
            "2:",
            "mov ss, {ss:x}",
            "mov ds, {ds:x}",
            "mov es, {ds:x}",
            cs = in(reg) cs as u64,
            ss = in(reg) ss,
            ds = in(reg) ds,
            tmp = out(reg) _,
        );
    }
}

unsafe fn build_page_tables(pge: bool, gb: bool) {
    unsafe {
        let g = if pge { G } else { 0 };
        let kpdpt = &mut *(&raw mut KPDPT);
        let kpd = &mut *(&raw mut KPD);
        for i in 0..4 {
            for j in 0..512 {
                kpd[i].0[j] = (((i * 512 + j) as u64) << 21) | P | RW | PS | g;
            }
            kpdpt.0[i] = (&raw const kpd[i]) as u64 | P | RW;
        }
        for i in 4..512 {
            kpdpt.0[i] = if gb { ((i as u64) << 30) | P | RW | PS | g } else { 0 };
        }
        let pml4s = &mut *(&raw mut PML4);
        let updpt = &mut *(&raw mut UPDPT);
        let upd = &mut *(&raw mut UPD);
        let upt = &mut *(&raw mut UPT);
        let ustack = &*(&raw const USTACK);
        let udata = &*(&raw const UDATA);
        for s in 0..2 {
            pml4s[s].0[0] = (&raw const KPDPT) as u64 | P | RW;
            pml4s[s].0[1] = (&raw const updpt[s]) as u64 | P | RW | US;
            updpt[s].0[0] = (&raw const upd[s]) as u64 | P | RW | US;
            upd[s].0[0] = (&raw const upt[s]) as u64 | P | RW | US;
            upt[s].0[0] = (&raw const UCODE) as u64 | P | US; // read-only
            // Space A maps both stacks (so thread B can run in it);
            // space B maps only B's.
            for k in 0..8 {
                if s == 0 || k >= 4 {
                    upt[s].0[1 + k] = (&raw const ustack[k]) as u64 | P | RW | US;
                }
            }
            for k in 0..256 {
                upt[s].0[16 + k] = (&raw const udata[k]) as u64 | P | RW | US;
            }
        }
    }
}

fn interrupts_off() -> u64 {
    let f: u64;
    unsafe { asm!("pushfq", "pop {}", "cli", out(reg) f) };
    f
}

fn interrupts_restore(f: u64) {
    if f & 0x200 != 0 {
        unsafe { asm!("sti", options(nomem, nostack)) };
    }
}

pub fn timer_pairs(out: &mut [u32]) {
    for o in out.iter_mut() {
        let t0 = tsc();
        let t1 = tsc();
        *o = (t1 - t0) as u32;
    }
}

// ----------------------------------------------------------------------
// Second processor: answers each ping with a pong
// ----------------------------------------------------------------------

#[repr(align(64))]
struct Line(AtomicU64);
static PING: Line = Line(AtomicU64::new(0));
static PONG: Line = Line(AtomicU64::new(0));
static AP_STOP: AtomicBool = AtomicBool::new(false);
static AP_STARTED: AtomicBool = AtomicBool::new(false);
static AP_DONE: AtomicBool = AtomicBool::new(false);

extern "efiapi" fn ap_main(_arg: *mut c_void) {
    AP_STARTED.store(true, Ordering::Release);
    let mut expect = 1u64;
    loop {
        if PING.0.load(Ordering::Acquire) == expect {
            PONG.0.store(expect, Ordering::Release);
            expect += 1;
        } else if AP_STOP.load(Ordering::Relaxed) {
            break;
        }
    }
    AP_DONE.store(true, Ordering::Release);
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
    super::cross_core(&mut p, &mut b);
    match p.take() {
        Ok(()) => {
            super::measure(&mut p, &mut b);
            p.release();
        }
        Err(e) => {
            let _ = writeln!(p, "probe did not take the CPU: {}", e);
        }
    }
    let _ = writeln!(p, "\n== done ==");
    p.finish();
    if p.info.hypervisor {
        halt(0x10);
    }
    0
}
