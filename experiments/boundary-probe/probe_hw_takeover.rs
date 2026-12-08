//! CPU takeover, address-space switching and page-table helpers for `Probe`.
use super::asm;
use super::tsc_start;
use core::fmt;
use super::{
    DescPtr, EFER, G, GDT, IDT, KCODE, KDATA, KPD, KPDPT, KSTACK, LSTAR, MAX_SAMPLES, P, PML4,
    probe_enter_user, probe_exc_table, probe_int80, probe_kstack_top, probe_syscall_entry,
    probe_cur, probe_thread_cr3, probe_thread_regs, probe_thread_rip, probe_thread_rsp, probe_user_b,
    probe_user_end, probe_user_start, Pcid, Probe, Space, UserMode, read_cr, rdmsr, REPORT, RW, SFMASK,
    STAR, TSS, TSS_SEL, Tss, tsc, UCODE, UDATA, USER_BASE, USER_DATA, USER_STACK_A,
    USER_STACK_B, USTACK, UPD, UPDPT, UPT, US, PS, CR4_PCIDE, CR4_PGE, CR4_SMAP, CR4_SMEP,
    write_cr3, write_cr4, wrmsr, read_desc, write_desc,
};

/// What `release` found and restored.
pub(super) struct Handover {
    /// The firmware's task register selector, saved by `take`.
    tr: u16,
    /// The task register after the release.
    tr_now: u16,
    /// Firmware interrupt gates that switch to an IST stack; `None` if the
    /// firmware's interrupt table lies outside the probe's identity map.
    ist_gates: Option<u32>,
    tr_loaded: bool,
    /// `DE_CFG` restored and read back: `None` if the probe left it
    /// unchanged.
    de_cfg: Option<bool>,
    /// `SPEC_CTRL` restored and read back at the release: `None` if it
    /// already held the firmware's value.
    spec_ctrl: Option<bool>,
}

impl Handover {
    /// The firmware has its own task register back, or it had none and no
    /// interrupt gate of its needs one.
    pub(super) fn ok(&self) -> bool {
        let tr = if self.tr != 0 {
            self.tr_loaded && self.tr_now == self.tr
        } else {
            self.ist_gates == Some(0)
        };
        tr && self.de_cfg != Some(false) && self.spec_ctrl != Some(false)
    }
}

impl fmt::Display for Handover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.tr != 0 && self.ok() {
            write!(f, "firmware task register {:#x} restored", self.tr)?;
        } else if self.tr != 0 {
            write!(f, "firmware task register {:#x} not restored (TR now {:#x})", self.tr, self.tr_now)?;
        } else {
            write!(f, "firmware had no task register (selector 0), which LTR cannot load; the probe's TSS stays in TR")?;
        }
        match self.ist_gates {
            Some(n) => write!(f, "; firmware interrupt gates using an IST stack: {}", n)?,
            None => write!(f, "; firmware interrupt table not readable")?,
        }
        match self.de_cfg {
            None => write!(f, "; DE_CFG not changed by the probe")?,
            Some(true) => write!(f, "; DE_CFG restored and read back")?,
            Some(false) => write!(f, "; DE_CFG NOT restored (write refused or read-back mismatch)")?,
        }
        match self.spec_ctrl {
            None => {}
            Some(true) => write!(f, "; SPEC_CTRL restored at release and read back")?,
            Some(false) => write!(f, "; SPEC_CTRL NOT restored (write refused or read-back mismatch)")?,
        }
        write!(f, "; global translations flushed")
    }
}

impl Probe {
    /// Takes the CPU from the firmware: own GDT, TSS, IDT, page tables
    /// and system-call registers. Interrupts stay off until `release`.
    pub(super) fn take(&mut self) -> Result<(), &'static str> {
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
            asm!("str {0:x}", out(reg) s.tr, options(nomem, nostack));
            // A later take: TR may hold the selector the probe left there
            // because the firmware had none, or a TSS the firmware has
            // loaded since. The type field of the firmware's current GDT
            // entry tells a busy TSS apart; it is read as one byte, so its
            // address need not be aligned.
            let sel = (s.tr & !7) as u64;
            let desc_type = (s.tr != 0 && sel + 7 <= s.gdtr.limit as u64)
                .then(|| ((s.gdtr.base + sel + 5) as *const u8).read_volatile() & 0xF);
            match crate::handover::task_register(s.tr, self.left_tr, desc_type) {
                crate::handover::TaskRegister::Firmware(tr) => s.tr = tr,
                crate::handover::TaskRegister::ProbeLeft => s.tr = 0,
                crate::handover::TaskRegister::Ambiguous => {
                    // Nothing has been changed yet.
                    interrupts_restore(s.rflags);
                    return Err("task register holds the probe's old selector, but the firmware's GDT has a busy TSS there");
                }
            }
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

            // Clearing PGE flushes every translation, the firmware's global
            // ones included, before the probe's tables are loaded; the
            // probe's own PGE comes back after its CR3.
            let mut cr4 = s.cr4 & !(CR4_SMAP | CR4_SMEP | CR4_PCIDE);
            write_cr4(cr4 & !CR4_PGE);
            write_cr3(pml4(0));
            if self.info.pge {
                cr4 |= CR4_PGE;
            }
            write_cr4(cr4);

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

    /// Gives the CPU back to the firmware: page tables with every global
    /// translation flushed, descriptor tables, segments, the task register
    /// and the system-call registers. Interrupts come back last.
    pub(super) fn release(&mut self) -> Handover {
        let limit = if self.info.pdpe1gb { 512u64 << 30 } else { 4u64 << 30 };
        let mut h = Handover { tr: self.saved.tr, tr_now: 0, ist_gates: None, tr_loaded: false, de_cfg: None, spec_ctrl: None };
        if !self.owned {
            return h;
        }
        // Needs the probe's interrupt table, for a #GP-safe MSR write.
        h.de_cfg = self.restore_mitigations();
        h.spec_ctrl = self.restore_spec_ctrl();
        unsafe {
            let s = &self.saved;
            write_cr3(pml4(0));

            // Read with the probe's identity map, which covers the
            // firmware's tables if they lie below `limit`.
            let (gdt_base, gdt_limit) = (s.gdtr.base, s.gdtr.limit as u64);
            let (idt_base, idt_limit) = (s.idtr.base, s.idtr.limit as u64);
            // Firmware interrupt gates that switch to an IST stack, which
            // the CPU finds through the task register.
            if idt_base + idt_limit < limit {
                let mut n = 0u32;
                for v in 0..(idt_limit + 1) / 16 {
                    let lo = read_desc(idt_base + 16 * v);
                    if lo & (1 << 47) != 0 && (lo >> 32) & 7 != 0 {
                        n += 1;
                    }
                }
                h.ist_gates = Some(n);
            }
            // The firmware's TSS descriptor is marked busy since the
            // firmware loaded it, and LTR needs it available. Clear the
            // busy bit while the probe's writable identity map is active.
            let sel = (s.tr & !7) as u64;
            let tr_ok = s.tr != 0 && sel + 15 <= gdt_limit && gdt_base + sel + 16 <= limit;
            if tr_ok {
                let d = gdt_base + sel;
                write_desc(d, read_desc(d) & !(1 << 41));
            }

            // Clearing PGE flushes every translation, the probe's global
            // ones included, and keeps the probe's tables from adding
            // global entries before the switch; the firmware's PGE comes
            // back after its CR3.
            write_cr4(s.cr4 & !CR4_PGE);
            write_cr3(s.cr3);
            write_cr4(s.cr4);
            wrmsr(STAR, s.star);
            wrmsr(LSTAR, s.lstar);
            wrmsr(SFMASK, s.sfmask);
            wrmsr(EFER, s.efer);
            asm!("lgdt [{}]", in(reg) &raw const s.gdtr, options(nostack));
            load_segments(s.cs, s.ss, s.ds);
            asm!("mov es, {0:x}", "mov fs, {1:x}", "mov gs, {2:x}",
                 in(reg) s.es, in(reg) s.fs, in(reg) s.gs, options(nostack));
            if tr_ok {
                asm!("ltr {0:x}", in(reg) s.tr, options(nostack));
                h.tr_loaded = true;
            }
            asm!("lidt [{}]", in(reg) &raw const s.idtr, options(nostack));
            asm!("str {0:x}", out(reg) h.tr_now, options(nomem, nostack));
            interrupts_restore(s.rflags);
        }
        self.left_tr = crate::handover::left_after_release(self.saved.tr, h.tr_now);
        self.owned = false;
        h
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
            let t0 = tsc_start();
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

    /// Runs the user program in `mode` for `out.len()` samples; the paired
    /// modes alternate system calls 0 and 1.
    pub fn user_run(&mut self, mode: UserMode, space: Space, out: &mut [u32]) {
        self.user_run_calls(mode, space, (0, 1), out);
    }

    /// As `user_run`, with the two calls the paired modes alternate.
    pub fn user_run_calls(&mut self, mode: UserMode, space: Space, calls: (u8, u8), out: &mut [u32]) {
        let n = out.len().min(MAX_SAMPLES);
        let arg = mode as u64 | (calls.0 as u64) << 8 | (calls.1 as u64) << 16;
        unsafe {
            probe_cur = 0;
            probe_thread_rsp = [USER_STACK_A, USER_STACK_B];
            probe_thread_regs = [0; 12];
            probe_thread_cr3 = match space {
                Space::One => [0, 0],
                Space::Two => [self.cr3_value(0), self.cr3_value(1)],
            };
            write_cr3(if space == Space::Two { self.cr3_value(0) } else { pml4(0) });
            probe_enter_user(arg, n as u64, USER_DATA, USER_BASE, USER_STACK_A);
            write_cr3(pml4(0));
            let data = &*((&raw const UDATA) as *const [u32; 256 * 1024]);
            out[..n].copy_from_slice(&data[..n]);
        }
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

pub(super) fn interrupts_off() -> u64 {
    let f: u64;
    unsafe { asm!("pushfq", "pop {}", "cli", out(reg) f) };
    f
}

pub(super) fn interrupts_restore(f: u64) {
    if f & 0x200 != 0 {
        unsafe { asm!("sti", options(nomem, nostack)) };
    }
}
