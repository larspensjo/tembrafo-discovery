//! Zen 3 mitigations for `Probe` (R25): the machine state they need, the
//! run-time placement of Linux's SRSO alias thunks, and the ring-0 parts.
//! The sequences themselves are assembly in `probe_hw_traps.rs`.
use super::{asm, cpuid, tsc, tsc_start, Probe};

const MSR_PATCH_LEVEL: u32 = 0x8B;
const MSR_SPEC_CTRL: u32 = 0x48;
const MSR_PRED_CMD: u32 = 0x49;
const MSR_DE_CFG: u32 = 0xC001_1029;
const DE_CFG_LFENCE_SERIALIZE: u64 = 1 << 1;
const PRED_CMD_IBPB: u64 = 1 << 0;
const PRED_CMD_SBPB: u64 = 1 << 7;
const SPEC_CTRL_STIBP_SSBD: u64 = (1 << 1) | (1 << 2);

/// Bits in which Linux's `srso_alias_safe_ret` differs from
/// `srso_alias_untrain_ret` (arch/x86/kernel/vmlinux.lds.S, v7.3): 2, 8, 14
/// and 20. The untraining sequence is 2 MiB aligned, so the two addresses
/// alias in the Zen 3 branch target buffer.
const SRSO_ALIAS_BITS: usize = (1 << 2) | (1 << 8) | (1 << 14) | (1 << 20);
const SRSO_AREA_LEN: usize = 4 << 20;

/// Room for a 2 MiB-aligned untraining sequence and its alias. The
/// probe's page tables map it writable and executable, like all memory.
static mut SRSO_AREA: [u8; SRSO_AREA_LEN] = [0; SRSO_AREA_LEN];

unsafe extern "sysv64" {
    pub(super) fn probe_rdmsr_safe(msr: u32, out: *mut u64) -> u64;
    pub(super) fn probe_wrmsr_safe(msr: u32, value: u64) -> u64;
    static probe_untrain_sites: [u64; 4];
    static probe_thunk_sites: [u64; 2];
    fn probe_part_ret();
    fn probe_part_verw();
    fn probe_part_ibpb();
    fn probe_part_sbpb();
    fn probe_part_fill();
    fn probe_part_untrain();
    fn probe_part_cpuid();
    fn probe_write_ibpb();
    fn probe_body();
    fn probe_body_thunk();
}

/// What the probe found and set before measuring the mitigations.
#[derive(Clone, Copy, Default)]
pub struct MitEnv {
    /// Microcode patch level, MSR 0x8B (`MSR_AMD64_PATCH_LEVEL`).
    pub ucode: Option<u64>,
    /// `DE_CFG` as found, and read back after setting bit 1 as Linux does.
    pub de_cfg: Option<u64>,
    pub de_cfg_now: Option<u64>,
    /// `SPEC_CTRL` as found; whether a write setting STIBP and SSBD was
    /// accepted, and what read back after it; whether the original value
    /// was then restored and read back (`spec_ctrl_writable`, which gates
    /// the timing row).
    pub spec_ctrl: Option<u64>,
    pub spec_ctrl_accepted: bool,
    pub spec_ctrl_writable: bool,
    pub spec_ctrl_set: Option<u64>,
    /// Writes to `PRED_CMD` accepted: IBPB (bit 0) and SBPB (bit 7). Linux
    /// v7.3 on bare-metal family 19h takes an accepted SBPB write as the
    /// sign of the IBPB-extending (Inception) microcode
    /// (arch/x86/kernel/cpu/amd.c).
    pub ibpb: bool,
    pub sbpb: bool,
    /// CPUID Fn8000_0008 EBX and Fn8000_0021 EAX, the speculation-control
    /// bits the CPU or hypervisor reports.
    pub cpuid_80000008_ebx: u32,
    pub cpuid_80000021_eax: Option<u32>,
    /// Where the alias pair was placed.
    pub untrain_at: u64,
    pub safe_ret_at: u64,
}

#[derive(Clone, Copy)]
pub enum Part {
    /// A call to a bare RET: the baseline every other part includes.
    Ret,
    Verw,
    Ibpb,
    Sbpb,
    Fill,
    IbpbFill,
    Untrain,
    /// The system-call body with a plain RET, and through the thunk.
    Body,
    BodyThunk,
    /// CPUID leaf 0: always a VM exit in a guest, a reference for the
    /// cost of one.
    Cpuid,
    /// A `SPEC_CTRL` write that alternates setting and clearing STIBP and
    /// SSBD; timed without the call.
    SpecCtrl,
}

/// Times `per` calls of `$f` per sample.
macro_rules! time_calls {
    ($out:expr, $per:expr, $f:path) => {
        for o in $out.iter_mut() {
            let t0 = tsc_start();
            for _ in 0..$per {
                unsafe {
                    asm!("call {f}", f = sym $f,
                         inout("rdi") 5u64 => _, inout("rsi") 3u64 => _,
                         clobber_abi("sysv64"))
                };
            }
            *o = (tsc() - t0) as u32;
        }
    };
}

impl Probe {
    /// `rdmsr` that returns `None` on a #GP. Only while the probe owns the CPU.
    pub(super) fn rdmsr_safe(&self, msr: u32) -> Option<u64> {
        if !self.owned {
            return None;
        }
        let mut v = 0u64;
        (unsafe { probe_rdmsr_safe(msr, &mut v) } == 0).then_some(v)
    }

    /// `wrmsr` that returns `false` on a #GP. Only while the probe owns the CPU.
    pub(super) fn wrmsr_safe(&self, msr: u32, v: u64) -> bool {
        self.owned && unsafe { probe_wrmsr_safe(msr, v) } == 0
    }

    /// Reads the mitigation state, makes LFENCE dispatch serializing as
    /// Linux does, and places and patches the SRSO alias thunks. Called
    /// once, after `take` and before any timing. `release` restores
    /// `DE_CFG`.
    pub fn prepare_mitigations(&mut self) -> MitEnv {
        let mut e = MitEnv::default();
        e.ucode = self.rdmsr_safe(MSR_PATCH_LEVEL);
        e.de_cfg = self.rdmsr_safe(MSR_DE_CFG);
        if let Some(v) = e.de_cfg {
            if v & DE_CFG_LFENCE_SERIALIZE == 0 && self.wrmsr_safe(MSR_DE_CFG, v | DE_CFG_LFENCE_SERIALIZE) {
                self.saved.de_cfg = Some(v);
            }
            e.de_cfg_now = self.rdmsr_safe(MSR_DE_CFG);
        }
        e.spec_ctrl = self.rdmsr_safe(MSR_SPEC_CTRL);
        if let Some(v) = e.spec_ctrl {
            // The exact value the timed loop writes, through the
            // recoverable writer; then the original value back.
            e.spec_ctrl_writable = self.wrmsr_safe(MSR_SPEC_CTRL, v | SPEC_CTRL_STIBP_SSBD);
            e.spec_ctrl_accepted = e.spec_ctrl_writable;
            if e.spec_ctrl_writable {
                // From here the register may differ from the firmware's
                // value until a restore is read back; `release` retries.
                self.saved.spec_ctrl = Some(v);
                e.spec_ctrl_set = self.rdmsr_safe(MSR_SPEC_CTRL);
                let restored = self.wrmsr_safe(MSR_SPEC_CTRL, v) && self.rdmsr_safe(MSR_SPEC_CTRL) == Some(v);
                if restored {
                    self.saved.spec_ctrl = None;
                }
                e.spec_ctrl_writable = restored;
            }
        }
        e.ibpb = self.wrmsr_safe(MSR_PRED_CMD, PRED_CMD_IBPB);
        e.sbpb = self.wrmsr_safe(MSR_PRED_CMD, PRED_CMD_SBPB);
        e.cpuid_80000008_ebx = cpuid(0x8000_0008, 0).1;
        if cpuid(0x8000_0000, 0).0 >= 0x8000_0021 {
            e.cpuid_80000021_eax = Some(cpuid(0x8000_0021, 0).0);
        }
        let (u, s) = place_srso_alias();
        e.untrain_at = u;
        e.safe_ret_at = s;
        e
    }

    /// Ring 0: `per` operations per sample.
    pub fn part(&mut self, out: &mut [u32], part: Part, per: usize, env: &MitEnv) {
        match part {
            Part::Ret => time_calls!(out, per, probe_part_ret),
            Part::Verw => time_calls!(out, per, probe_part_verw),
            Part::Ibpb => time_calls!(out, per, probe_part_ibpb),
            Part::Sbpb => time_calls!(out, per, probe_part_sbpb),
            Part::Fill => time_calls!(out, per, probe_part_fill),
            Part::IbpbFill => time_calls!(out, per, probe_write_ibpb),
            Part::Untrain => time_calls!(out, per, probe_part_untrain),
            Part::Body => time_calls!(out, per, probe_body),
            Part::BodyThunk => time_calls!(out, per, probe_body_thunk),
            Part::Cpuid => time_calls!(out, per, probe_part_cpuid),
            Part::SpecCtrl => {
                let base = env.spec_ctrl.unwrap_or(0);
                let vals = [base | SPEC_CTRL_STIBP_SSBD, base];
                for o in out.iter_mut() {
                    let t0 = tsc_start();
                    for i in 0..per {
                        unsafe { super::wrmsr(MSR_SPEC_CTRL, vals[i & 1]) };
                    }
                    *o = (tsc() - t0) as u32;
                }
                unsafe { super::wrmsr(MSR_SPEC_CTRL, base) };
            }
        }
    }

    /// Puts `DE_CFG` back if `prepare_mitigations` changed it, and reads
    /// it back. `None` if there was nothing to restore; otherwise whether
    /// the write was accepted and the register holds the saved value.
    pub(super) fn restore_mitigations(&mut self) -> Option<bool> {
        let v = self.saved.de_cfg.take()?;
        Some(self.wrmsr_safe(MSR_DE_CFG, v) && self.rdmsr_safe(MSR_DE_CFG) == Some(v))
    }

    /// Puts `SPEC_CTRL` back if a write of the probe's was accepted and no
    /// restore has been read back since. `None` if there was nothing to
    /// restore; otherwise whether the register now holds the saved value.
    pub(super) fn restore_spec_ctrl(&mut self) -> Option<bool> {
        let v = self.saved.spec_ctrl.take()?;
        Some(self.wrmsr_safe(MSR_SPEC_CTRL, v) && self.rdmsr_safe(MSR_SPEC_CTRL) == Some(v))
    }
}

/// Writes Linux v7.3's `srso_alias_untrain_ret`, `srso_alias_safe_ret` and
/// `srso_alias_return_thunk` (arch/x86/lib/retpoline.S) into `SRSO_AREA`,
/// the untraining sequence at a 2 MiB boundary and the safe return at that
/// address with bits 2, 8, 14 and 20 set, and patches the call sites in
/// the probe's code to reach them with direct CALL and JMP instructions,
/// as Linux's alternatives do: the CALLs that untrain on entry, and the
/// JMPs with which the system-call body and policy A's `write_ibpb`
/// return. Returns both addresses.
fn place_srso_alias() -> (u64, u64) {
    unsafe {
        let base = (&raw mut SRSO_AREA) as *mut u8;
        let a = (base as usize + (2 << 20) - 1) & !((2 << 20) - 1);
        let s = a + SRSO_ALIAS_BITS;
        assert!(s + 16 <= base as usize + SRSO_AREA_LEN);
        let thunk = s + 7;
        let put = |at: usize, bytes: &[u8]| {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len());
        };
        let rel = |from_end: usize, to: usize| -> [u8; 4] {
            let d = to as i64 - from_end as i64;
            assert!(d >= i32::MIN as i64 && d <= i32::MAX as i64);
            (d as i32).to_le_bytes()
        };
        // srso_alias_untrain_ret: ASM_NOP2; lfence; jmp srso_alias_return_thunk
        put(a, &[0x66, 0x90, 0x0F, 0xAE, 0xE8, 0xE9]);
        put(a + 6, &rel(a + 10, thunk));
        // srso_alias_safe_ret: lea rsp, [rsp + 8]; ret; int3
        put(s, &[0x48, 0x8D, 0x64, 0x24, 0x08, 0xC3, 0xCC]);
        // srso_alias_return_thunk: call srso_alias_safe_ret; ud2
        put(thunk, &[0xE8]);
        put(thunk + 1, &rel(thunk + 5, s));
        put(thunk + 5, &[0x0F, 0x0B]);
        for &site in (&*(&raw const probe_untrain_sites)).iter() {
            put(site as usize + 1, &rel(site as usize + 5, a));
        }
        for &site in (&*(&raw const probe_thunk_sites)).iter() {
            put(site as usize + 1, &rel(site as usize + 5, thunk));
        }
        // CPUID serializes, so no stale copy of the patched code runs.
        let _ = cpuid(0, 0);
        (a as u64, s as u64)
    }
}
