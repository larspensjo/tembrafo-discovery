//! Firmware discovery, reporting and file output methods for `Probe`.
use super::{
    bs, common, cpuid, lfence_always_serializing, tsc, File, Info, LoadedImage, MpServices, Pcid, Probe, Saved,
    SimpleFs, Slot, SystemTable, CAPS, LOADED_IMAGE_GUID, MP_SERVICES_GUID, REPORT,
    SIMPLE_FS_GUID,
};
use core::ffi::c_void;
use core::fmt::Write;

impl Probe {
    pub(super) fn new(image: *mut c_void, st: *mut SystemTable) -> Probe {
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
                cpuid1_eax: eax1,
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
                lfence_serializing: lfence_always_serializing(),
                tsc_hz: hz[1],
                tsc_spread: hz[2] - hz[0],
                cpus: None,
            },
            image,
            st,
            report_len: 0,
            saved: Saved::default(),
            pcid: Pcid::Off,
            owned: false,
            left_tr: None,
        };
        if let Some(mp) = p.mp() {
            let (mut n, mut enabled) = (0usize, 0usize);
            if (mp.get_number_of_processors)(mp, &mut n, &mut enabled) == 0 {
                p.info.cpus = Some(n);
            }
        }
        p
    }

    pub fn caps(&self) -> &'static [Slot] {
        unsafe { &*(&raw const CAPS) }
    }

    pub(super) fn mp(&self) -> Option<&'static mut MpServices> {
        if self.owned {
            return None;
        }
        let mut ptr: *mut c_void = core::ptr::null_mut();
        let s = (bs(self.st).locate_protocol)(&MP_SERVICES_GUID, core::ptr::null_mut(), &mut ptr);
        if s != 0 || ptr.is_null() { None } else { Some(unsafe { &mut *(ptr as *mut MpServices) }) }
    }

    pub(super) fn finish(&mut self) {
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
