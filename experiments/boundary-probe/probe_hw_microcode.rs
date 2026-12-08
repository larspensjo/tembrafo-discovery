//! Microcode loading for `Probe` (R25): reads `\AuthenticAMD.bin` from the
//! boot volume, reads every measured processor's patch level before
//! phase 1, and writes a patch's address to `PATCH_LOADER` on the boot
//! processor and then on the second processors the probe uses, reading
//! the patch level back on each. Which patch, which processor is written
//! and whether phase 2 runs is decided in safe code (`ucode.rs`,
//! `probe.rs`).
//!
//! As in Linux v7.3 (`__apply_microcode_amd`, `load_ucode_amd_bsp`,
//! `apply_microcode_amd`, `arch/x86/kernel/cpu/microcode/amd.c`): the MSR
//! takes the linear address of the patch header, and success is the patch
//! level reading back as the patch ID. A second processor is written also
//! at the patch's own level, for an SMT sibling. Linux flushes the patch's
//! mapping afterwards only on family 17h. The patch level lasts until the
//! next reset.
//!
//! Every MSR access outside the probe's own takeover goes through
//! `with_gp_recovery`, on whichever processor makes it, so a #GP is
//! reported instead of reaching the firmware's handler.
use super::mitigations::{probe_rdmsr_safe, probe_wrmsr_safe};
use super::takeover::{interrupts_off, interrupts_restore};
use super::{
    asm, bs, probe_exc_table, read_desc, DescPtr, File, FwError, LoadedImage, Page, Probe, SimpleFs, Target, LOADED_IMAGE_GUID,
    SIMPLE_FS_GUID, ZERO_PAGE,
};
use crate::ucode::{self, Core, Written};
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const MSR_PATCH_LEVEL: u32 = 0x8B;
const MSR_PATCH_LOADER: u32 = 0xC001_0020;
/// The name on the boot volume.
pub const FILE_NAME: &str = "\\AuthenticAMD.bin";
/// The probe's buffer holds exactly the largest file `ucode::fits` accepts.
static mut MC_FILE: [u8; ucode::FILE_MAX] = [0; ucode::FILE_MAX];
static MC_FILE_READ: AtomicBool = AtomicBool::new(false);
/// The patch, copied to its own pages.
static mut MC_PATCH: [Page; 2] = [ZERO_PAGE; 2];
/// The interrupt table `with_gp_recovery` loads: one processor at a time.
static mut LOCAL_IDT: [u64; 512] = [0; 512];

/// One processor the probe measures: `target` is `None` for the boot
/// processor. `error` is the firmware call that failed there, if any.
#[derive(Clone, Copy)]
pub struct CoreLoad {
    pub target: Option<Target>,
    pub core: Core,
    pub error: Option<FwError>,
}

impl CoreLoad {
    fn new(target: Option<Target>) -> CoreLoad {
        CoreLoad { target, core: Core::new(), error: None }
    }

    fn fail(&mut self, e: FwError) {
        self.error = Some(e);
        self.core.failed = true;
    }
}

/// The boot processor first, then one entry per measured second
/// processor, in the order of the targets.
pub type Cores = [Option<CoreLoad>; 3];

/// What the load itself reports beyond each processor's record.
pub struct LoadReport {
    /// Why the boot processor was not reached, if it was not.
    pub take_error: Option<&'static str>,
    /// The CPU went back to the firmware as it was. If not, no second
    /// processor was written.
    pub handover_ok: bool,
}

/// Runs `f` with interrupts off and an interrupt table that recovers a
/// #GP at `probe_rdmsr_safe` and `probe_wrmsr_safe`: a copy of this
/// processor's current table whose vector 13 enters the probe's handler
/// through the current code segment. Puts the table and the interrupt
/// flag back afterwards. For the firmware-owned boot processor and for
/// second processors, one at a time; not while the probe owns the CPU.
fn with_gp_recovery<R>(f: impl FnOnce() -> R) -> R {
    let flags = interrupts_off();
    let mut old = DescPtr::default();
    let cs: u16;
    unsafe {
        asm!("sidt [{}]", in(reg) &raw mut old, options(nostack));
        asm!("mov {0:x}, cs", out(reg) cs, options(nomem, nostack));
        let idt = &mut *(&raw mut LOCAL_IDT);
        let (base, limit) = (old.base, old.limit as usize);
        let entries = ((limit + 1) / 16).min(256);
        for i in 0..512 {
            idt[i] = if i < 2 * entries { read_desc(base + 8 * i as u64) } else { 0 };
        }
        let h = (&*(&raw const probe_exc_table))[13];
        idt[26] = (h & 0xFFFF) | ((cs as u64) << 16) | (0x8E << 40) | (((h >> 16) & 0xFFFF) << 48);
        idt[27] = h >> 32;
        let new = DescPtr { limit: (entries.max(14) * 16 - 1) as u16, base: idt.as_ptr() as u64 };
        asm!("lidt [{}]", in(reg) &new, options(nostack));
    }
    let r = f();
    unsafe { asm!("lidt [{}]", in(reg) &raw const old, options(nostack)) };
    interrupts_restore(flags);
    r
}

/// Only inside `with_gp_recovery`, or while the probe owns the CPU.
fn rdmsr_recovered(msr: u32) -> Option<u64> {
    let mut v = 0u64;
    (unsafe { probe_rdmsr_safe(msr, &mut v) } == 0).then_some(v)
}

/// Only inside `with_gp_recovery`, or while the probe owns the CPU.
fn wrmsr_recovered(msr: u32, v: u64) -> bool {
    unsafe { probe_wrmsr_safe(msr, v) == 0 }
}

impl Probe {
    /// Reads `\AuthenticAMD.bin` from the volume the probe was loaded from.
    /// Only once per boot. Only `EFI_NOT_FOUND` from opening the file
    /// counts as an absent file; every other failure keeps its status.
    pub fn read_microcode_file(&self) -> Result<&'static [u8], ucode::FileError> {
        use ucode::FileError::Io;
        if MC_FILE_READ.swap(true, Ordering::SeqCst) {
            return Err(Io("reading the microcode file a second time", 0));
        }
        let b = bs(self.st);
        let mut li: *mut c_void = core::ptr::null_mut();
        let s = (b.handle_protocol)(self.image, &LOADED_IMAGE_GUID, &mut li);
        if s != 0 {
            return Err(Io("finding the loaded-image protocol", s));
        }
        let dev = unsafe { (*(li as *mut LoadedImage)).device };
        let mut fs: *mut c_void = core::ptr::null_mut();
        let s = (b.handle_protocol)(dev, &SIMPLE_FS_GUID, &mut fs);
        if s != 0 {
            return Err(Io("finding the boot device's file system", s));
        }
        let fs = fs as *mut SimpleFs;
        let mut root: *mut File = core::ptr::null_mut();
        let s = unsafe { ((*fs).open_volume)(fs, &mut root) };
        if s != 0 {
            return Err(Io("opening the boot volume", s));
        }
        let mut name = [0u16; 32];
        for (i, c) in FILE_NAME.bytes().enumerate() {
            name[i] = c as u16;
        }
        let buf = unsafe { &mut *(&raw mut MC_FILE) };
        // The status of the last read, for the report if it failed.
        let mut read_status = 0usize;
        let result = unsafe {
            let mut f: *mut File = core::ptr::null_mut();
            let s = ((*root).open)(root, &mut f, name.as_ptr(), 1, 0);
            if s != 0 {
                ((*root).close)(root);
                return Err(ucode::FileError::open(s));
            }
            let r = ucode::read_all(buf, |dst| {
                let mut n = dst.len();
                read_status = ((*f).read)(f, &mut n, dst.as_mut_ptr());
                (read_status == 0).then_some(n)
            });
            ((*f).close)(f);
            ((*root).close)(root);
            r
        };
        match result {
            Ok(len) => Ok(&buf[..len]),
            Err(ucode::ReadError::Read) => Err(Io("reading the microcode file", read_status)),
            Err(ucode::ReadError::TooLarge) => Err(ucode::FileError::TooLarge),
        }
    }

    /// Reads the patch level of the boot processor and of each target,
    /// writing nothing, while the firmware owns the machine. A level that
    /// raised #GP stays `None`; a processor the firmware did not run the
    /// read on is marked failed.
    pub fn read_levels(&mut self, targets: &[Option<Target>; 2]) -> Cores {
        let mut cores: Cores = [None; 3];
        let mut bsp = CoreLoad::new(None);
        bsp.core.firmware = with_gp_recovery(|| rdmsr_recovered(MSR_PATCH_LEVEL)).map(|v| v as u32);
        cores[0] = Some(bsp);
        for (k, t) in targets.iter().enumerate() {
            let Some(t) = *t else { continue };
            let mut c = CoreLoad::new(Some(t));
            match self.on_ap(t.number, ApWork::Read) {
                Ok(a) => c.core.firmware = a.before,
                Err(e) => c.fail(e),
            }
            cores[1 + k] = Some(c);
        }
        cores
    }

    /// Loads `patch`, whose ID is `id`, on the boot processor while the
    /// probe owns it, then on each second processor in `cores`, but there
    /// only if the boot processor's load took and the CPU went back to the
    /// firmware as it was. Fills in each processor's record.
    pub fn load_microcode(&mut self, patch: &[u8], id: u32, cores: &mut Cores) -> LoadReport {
        let mut r = LoadReport { take_error: None, handover_ok: true };
        assert!(patch.len() <= 2 * 4096);
        let addr = unsafe {
            let dst = &mut *((&raw mut MC_PATCH) as *mut [u8; 2 * 4096]);
            dst[..patch.len()].copy_from_slice(patch);
            dst.as_ptr() as u64
        };
        let Some(bsp) = cores[0].as_mut() else { return r };
        if let Err(e) = self.take() {
            r.take_error = Some(e);
            bsp.core.failed = true;
            return r;
        }
        bsp.core.before = self.rdmsr_safe(MSR_PATCH_LEVEL).map(|v| v as u32);
        if let Some(level) = bsp.core.before {
            bsp.core.written = if !ucode::boot_writes(level, id) {
                Written::NotNewer
            } else if self.wrmsr_safe(MSR_PATCH_LOADER, addr) {
                Written::Accepted
            } else {
                Written::Refused
            };
        }
        bsp.core.after = self.rdmsr_safe(MSR_PATCH_LEVEL).map(|v| v as u32);
        let took = bsp.core.written == Written::Accepted && bsp.core.after == Some(id);
        let h = self.release();
        if !h.ok() {
            use core::fmt::Write;
            r.handover_ok = false;
            if let Some(bsp) = cores[0].as_mut() {
                bsp.core.failed = true;
            }
            let _ = writeln!(self, "handover after the boot processor's load failed: {}; no second processor written", h);
            return r;
        }
        if !took {
            return r;
        }
        for c in cores[1..].iter_mut().flatten() {
            let Some(t) = c.target else { continue };
            match self.on_ap(t.number, ApWork::Load { addr, id }) {
                Ok(a) => {
                    c.core.before = a.before;
                    c.core.written = a.written;
                    c.core.after = a.after;
                }
                Err(e) => c.fail(e),
            }
        }
        r
    }

    /// Runs `ap_microcode` on processor `cpu` and waits up to 1 s.
    fn on_ap(&mut self, cpu: usize, work: ApWork) -> Result<ApResult, FwError> {
        let Some(mp) = self.mp() else {
            return Err(FwError { what: "no MP services", status: 0 });
        };
        let (addr, id) = match work {
            ApWork::Read => (0, 0),
            ApWork::Load { addr, id } => (addr, id),
        };
        AP_ADDR.store(addr, Ordering::SeqCst);
        AP_ID.store(id, Ordering::SeqCst);
        AP_DONE.store(false, Ordering::SeqCst);
        // Blocking: no event; the firmware waits up to the timeout.
        let s = (mp.startup_this_ap)(
            mp,
            ap_microcode,
            cpu,
            core::ptr::null_mut(),
            1_000_000,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        if s != 0 || !AP_DONE.load(Ordering::SeqCst) {
            return Err(FwError { what: "StartupThisAP for the microcode load failed", status: s });
        }
        let level = |v: u64| (v != NONE).then_some(v as u32);
        Ok(ApResult {
            before: level(AP_BEFORE.load(Ordering::SeqCst)),
            after: level(AP_AFTER.load(Ordering::SeqCst)),
            written: match AP_WROTE.load(Ordering::SeqCst) {
                1 => Written::Accepted,
                2 => Written::NotNewer,
                3 => Written::Refused,
                _ => Written::NotTried,
            },
        })
    }
}

#[derive(Clone, Copy)]
enum ApWork {
    Read,
    Load { addr: u64, id: u32 },
}

struct ApResult {
    before: Option<u32>,
    written: Written,
    after: Option<u32>,
}

/// A level that was not read.
const NONE: u64 = u64::MAX;
static AP_ADDR: AtomicU64 = AtomicU64::new(0);
static AP_ID: AtomicU32 = AtomicU32::new(0);
static AP_BEFORE: AtomicU64 = AtomicU64::new(NONE);
static AP_AFTER: AtomicU64 = AtomicU64::new(NONE);
/// 0: not written, 1: written, 2: not newer, 3: write raised #GP.
static AP_WROTE: AtomicU32 = AtomicU32::new(0);
static AP_DONE: AtomicBool = AtomicBool::new(false);

/// On a second processor, under `with_gp_recovery`: reads the patch
/// level; if `AP_ADDR` is set, writes the patch's address when
/// `ucode::second_writes` allows it and reads the level again.
extern "efiapi" fn ap_microcode(_arg: *mut c_void) {
    let addr = AP_ADDR.load(Ordering::SeqCst);
    let id = AP_ID.load(Ordering::SeqCst);
    let (before, wrote, after) = with_gp_recovery(|| {
        let before = rdmsr_recovered(MSR_PATCH_LEVEL);
        if addr == 0 {
            return (before, 0, None);
        }
        let wrote = match before {
            None => 0,
            Some(l) if !ucode::second_writes(l as u32, id) => 2,
            Some(_) if wrmsr_recovered(MSR_PATCH_LOADER, addr) => 1,
            Some(_) => 3,
        };
        (before, wrote, rdmsr_recovered(MSR_PATCH_LEVEL))
    });
    let level = |v: Option<u64>| v.map_or(NONE, |v| v as u32 as u64);
    AP_BEFORE.store(level(before), Ordering::SeqCst);
    AP_AFTER.store(level(after), Ordering::SeqCst);
    AP_WROTE.store(wrote, Ordering::SeqCst);
    AP_DONE.store(true, Ordering::SeqCst);
}
