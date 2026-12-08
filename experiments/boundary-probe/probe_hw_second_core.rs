//! Second-processor discovery, ping-pong measurements and AP entry point.
use super::takeover::{interrupts_off, interrupts_restore};
use super::{bs, tsc, tsc_start, FwError, Probe, ProcessorInfo, Target};
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

impl Probe {
    /// One sibling thread of the boot processor's core and one other
    /// core, as the firmware reports them. `None` in a slot means the
    /// firmware reported no such processor; an error means it could not
    /// be asked. Called once per boot, so that both phases and the
    /// microcode load use the same processors.
    pub fn ap_targets(&self) -> Result<[Option<Target>; 2], FwError> {
        let mut out = [None, None];
        let Some(mp) = self.mp() else { return Err(FwError { what: "no MP services", status: 0 }) };
        let mut me = 0usize;
        let s = (mp.who_am_i)(mp, &mut me);
        if s != 0 {
            return Err(FwError { what: "WhoAmI failed", status: s });
        }
        let mut info: ProcessorInfo = unsafe { core::mem::zeroed() };
        let s = (mp.get_processor_info)(mp, me, &mut info);
        if s != 0 {
            return Err(FwError { what: "GetProcessorInfo for the boot processor failed", status: s });
        }
        let (pkg, core) = (info.package, info.core);
        // A checked count: without it the topology is unknown, and no
        // second processor may be taken as absent.
        let (mut cpus, mut enabled) = (0usize, 0usize);
        let s = (mp.get_number_of_processors)(mp, &mut cpus, &mut enabled);
        if s != 0 {
            return Err(FwError { what: "GetNumberOfProcessors failed", status: s });
        }
        for n in 0..cpus {
            if n == me {
                continue;
            }
            let mut i: ProcessorInfo = unsafe { core::mem::zeroed() };
            let s = (mp.get_processor_info)(mp, n, &mut i);
            if s != 0 {
                return Err(FwError { what: "GetProcessorInfo failed", status: s });
            }
            if i.status & 0x2 == 0 {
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
        Ok(out)
    }

    /// Request and reply between this processor and `cpu` over two cache
    /// lines: this processor writes PING and waits for PONG; the other
    /// waits for PING and writes PONG. `per` round trips per sample.
    pub fn pingpong(&mut self, cpu: usize, out: &mut [u32], per: usize) -> Result<(), FwError> {
        let Some(mp) = self.mp() else { return Err(FwError { what: "no MP services", status: 0 }) };
        let b = bs(self.st);
        let mut event: *mut c_void = core::ptr::null_mut();
        let s = (b.create_event)(0, 8, core::ptr::null_mut(), core::ptr::null_mut(), &mut event);
        if s != 0 {
            return Err(FwError { what: "CreateEvent failed", status: s });
        }
        PING.0.store(0, Ordering::SeqCst);
        PONG.0.store(0, Ordering::SeqCst);
        AP_STOP.store(false, Ordering::SeqCst);
        AP_STARTED.store(false, Ordering::SeqCst);
        // Nonblocking: the firmware signals `event` once `ap_main` has
        // returned and the processor is free for the next call.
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
            (b.close_event)(event);
            return Err(FwError { what: "StartupThisAP failed", status: s });
        }
        let deadline = tsc() + self.info.tsc_hz;
        while !AP_STARTED.load(Ordering::Acquire) {
            if tsc() > deadline {
                AP_STOP.store(true, Ordering::SeqCst);
                self.wait_ap(event)?;
                return Err(FwError { what: "processor did not start within 1 s", status: 0 });
            }
        }
        let flags = interrupts_off();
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
        interrupts_restore(flags);
        AP_STOP.store(true, Ordering::SeqCst);
        self.wait_ap(event)
    }

    /// Waits up to 1 s, with interrupts on, for the firmware to signal that
    /// the processor has returned, then closes the event. On a timeout the
    /// event stays open, because the firmware may still signal it.
    fn wait_ap(&self, event: *mut c_void) -> Result<(), FwError> {
        const EFI_NOT_READY: usize = 0x8000_0000_0000_0006;
        let b = bs(self.st);
        let deadline = tsc() + self.info.tsc_hz;
        loop {
            match (b.check_event)(event) {
                0 => {
                    (b.close_event)(event);
                    return Ok(());
                }
                EFI_NOT_READY => {}
                s => return Err(FwError { what: "CheckEvent failed", status: s }),
            }
            if tsc() > deadline {
                return Err(FwError { what: "processor did not return to the firmware within 1 s", status: 0 });
            }
        }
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
}
