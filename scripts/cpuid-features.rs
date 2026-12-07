//! Prints the CPU features the lab inventory records: identity, cache
//! geometry, Platform QoS leaves and speculation-control bits.
//!
//! Build and run (single-file rustc, see the host rules in handoff.md):
//!     rustc -O --edition 2021 scripts/cpuid-features.rs -o <dir>/cpuid-features.exe
//!
//! Under a hypervisor (bit 31 of leaf 1 ECX) CPUID shows what the
//! hypervisor passes on, which may differ from bare metal.

use std::arch::x86_64::__cpuid_count;

fn bit(v: u32, b: u32) -> u32 {
    (v >> b) & 1
}

fn main() {
    let l0 = __cpuid_count(0, 0);
    let mut vendor = Vec::new();
    for r in [l0.ebx, l0.edx, l0.ecx] {
        vendor.extend_from_slice(&r.to_le_bytes());
    }
    println!("vendor {}, max basic leaf {:#x}", String::from_utf8_lossy(&vendor), l0.eax);

    let l1 = __cpuid_count(1, 0);
    let family = ((l1.eax >> 8) & 0xf) + ((l1.eax >> 20) & 0xff);
    let model = ((l1.eax >> 4) & 0xf) | (((l1.eax >> 16) & 0xf) << 4);
    println!("leaf 1: family {:#x} model {:#x} stepping {}, hypervisor bit {}", family, model, l1.eax & 0xf, bit(l1.ecx, 31));

    let mut brand = Vec::new();
    for leaf in 0x8000_0002u32..=0x8000_0004 {
        let r = __cpuid_count(leaf, 0);
        for x in [r.eax, r.ebx, r.ecx, r.edx] {
            brand.extend_from_slice(&x.to_le_bytes());
        }
    }
    println!("brand {}", String::from_utf8_lossy(&brand).trim_end_matches('\0').trim());

    let l7 = __cpuid_count(7, 0);
    println!("leaf 7.0: PQM(EBX 12)={} PQE(EBX 15)={} PKU(ECX 3)={} OSPKE(ECX 4)={} CET_SS(ECX 7)={}",
        bit(l7.ebx, 12), bit(l7.ebx, 15), bit(l7.ecx, 3), bit(l7.ecx, 4), bit(l7.ecx, 7));

    let lf = __cpuid_count(0xf, 0);
    let l10 = __cpuid_count(0x10, 0);
    let l10_1 = __cpuid_count(0x10, 1);
    println!("leaf F.0 EBX (max RMID) {:#x}; leaf 10.0 EBX L3 allocation(bit 1)={}; leaf 10.1 EAX {:#x} EDX {:#x}",
        lf.ebx, bit(l10.ebx, 1), l10_1.eax, l10_1.edx);

    let max_ext = __cpuid_count(0x8000_0000, 0).eax;
    println!("max extended leaf {:#x}", max_ext);

    let e8 = __cpuid_count(0x8000_0008, 0);
    println!("8000_0008 EBX={:#010x}: IBPB(12)={} IBRS(14)={} STIBP(15)={} STIBP_ALWAYS_ON(17)={} SSBD(24)={} VIRT_SSBD(25)={} SSB_NO(26)={} PSFD(28)={}",
        e8.ebx, bit(e8.ebx, 12), bit(e8.ebx, 14), bit(e8.ebx, 15), bit(e8.ebx, 17),
        bit(e8.ebx, 24), bit(e8.ebx, 25), bit(e8.ebx, 26), bit(e8.ebx, 28));

    for sub in 0..8 {
        let r = __cpuid_count(0x8000_001d, sub);
        let kind = r.eax & 0x1f;
        if kind == 0 {
            break;
        }
        let level = (r.eax >> 5) & 7;
        let sharing = ((r.eax >> 14) & 0xfff) + 1;
        let line = (r.ebx & 0xfff) + 1;
        let parts = ((r.ebx >> 12) & 0x3ff) + 1;
        let ways = ((r.ebx >> 22) & 0x3ff) + 1;
        let sets = r.ecx + 1;
        let kib = line as u64 * parts as u64 * ways as u64 * sets as u64 / 1024;
        println!("8000_001D.{}: L{} type {} line {} ways {} sets {} shared by {} threads, {} KiB",
            sub, level, kind, line, ways, sets, sharing, kib);
    }

    if max_ext >= 0x8000_001e {
        let e1e = __cpuid_count(0x8000_001e, 0);
        println!("8000_001E: threads per core {}", ((e1e.ebx >> 8) & 0xff) + 1);
    }
    if max_ext >= 0x8000_0020 {
        let e20 = __cpuid_count(0x8000_0020, 0);
        println!("8000_0020.0 EBX: L3BE(1)={} L3SBE(2)={} BMEC(3)={}", bit(e20.ebx, 1), bit(e20.ebx, 2), bit(e20.ebx, 3));
    }
    if max_ext >= 0x8000_0021 {
        let e21 = __cpuid_count(0x8000_0021, 0);
        println!("8000_0021 EAX={:#010x}: LFENCE_ALWAYS_SERIALIZING(2)={} VERW_CLEAR(5)={} AUTOIBRS(8)={} SBPB(27)={} IBPB_BRTYPE(28)={} SRSO_NO(29)={}",
            e21.eax, bit(e21.eax, 2), bit(e21.eax, 5), bit(e21.eax, 8),
            bit(e21.eax, 27), bit(e21.eax, 28), bit(e21.eax, 29));
    }
}
