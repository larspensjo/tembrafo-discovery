//! Second-processor discovery, ping-pong measurements and AP entry point.
use super::takeover::{interrupts_off, interrupts_restore};
use super::{bs, tsc, Probe, ProcessorInfo, Target};
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

impl Probe {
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
