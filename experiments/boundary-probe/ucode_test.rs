//! Native tests of `ucode.rs`, the parser the probe's microcode loader
//! uses. Build and run with `.\build.ps1 -Only ucode`. Synthetic files
//! cover every refusal; `ucode_tool.rs check` covers the real file.
#[path = "ucode.rs"]
#[allow(dead_code)]
mod ucode;

use ucode::*;

const CPU: u32 = 0x00A2_0F12; // Ryzen 7 5800X3D
const ID: u32 = 0x0a20_1211;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

/// A patch of `size` bytes: a header with `id`, `proc_rev_id` and the
/// chipset fields, then a filler byte.
fn patch(id: u32, proc_rev_id: u16, nb: u32, size: usize, fill: u8) -> Vec<u8> {
    let mut p = vec![fill; size];
    p[0..4].copy_from_slice(&0x0913_2024u32.to_le_bytes());
    p[4..8].copy_from_slice(&id.to_le_bytes());
    p[16..20].copy_from_slice(&nb.to_le_bytes());
    p[20..24].copy_from_slice(&0u32.to_le_bytes());
    p[24..26].copy_from_slice(&proc_rev_id.to_le_bytes());
    p
}

/// A container with an equivalence table of `(cpu, equiv_id)` and the
/// given patches.
fn container(equiv: &[(u32, u16)], patches: &[Vec<u8>]) -> Vec<u8> {
    let mut c = Vec::new();
    c.extend(MAGIC.to_le_bytes());
    c.extend(0u32.to_le_bytes());
    c.extend(((equiv.len() + 1) as u32 * 16).to_le_bytes());
    for &(cpu, id) in equiv.iter().chain([(0u32, 0u16)].iter()) {
        c.extend(cpu.to_le_bytes());
        c.extend([0u8; 8]);
        c.extend(id.to_le_bytes());
        c.extend([0u8; 2]);
    }
    for p in patches {
        c.extend(1u32.to_le_bytes());
        c.extend((p.len() as u32).to_le_bytes());
        c.extend(p);
    }
    c
}

fn no_patch(r: Result<Patch<'_>, Refusal>) -> &'static str {
    match r {
        Err(Refusal::NoPatch { why, .. }) => why,
        Err(e) => panic!("expected NoPatch, got {:?}", e),
        Ok(m) => panic!("expected NoPatch, found {:#x}", m.id),
    }
}

#[test]
fn sha256_vectors() {
    // FIPS 180-4 examples, and lengths around the padding boundary.
    assert_eq!(sha256(b"").to_vec(), hex("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"));
    assert_eq!(sha256(b"abc").to_vec(), hex("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    assert_eq!(
        sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq").to_vec(),
        hex("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1")
    );
    assert_eq!(sha256(&[b'a'; 1_000_000]).to_vec(), hex("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"));
    assert_eq!(sha256(&[0u8; 55]).to_vec(), hex("02779466cdec163811d078815c633f21901413081449002f24aa3e80f0b88ef7"));
    assert_eq!(sha256(&[0u8; 56]).to_vec(), hex("d4817aa5497628e7c77e6b606107042bbba3130888c5f47a375e6179be789fbb"));
    assert_eq!(sha256(&[0u8; 64]).to_vec(), hex("f5a5fd42d16a20302798ef6ed309979b43003d2320d9f0e8ea9831a92759fb4b"));
}

#[test]
fn patch_id_names_the_cpu() {
    assert_eq!(cpuid_of_patch(ID), CPU);
    assert_eq!(cpuid_of_patch(0x0a20_102e), 0x00A2_0F10);
    assert_eq!(family(CPU), 0x19);
}

#[test]
fn finds_the_patch_in_a_later_container() {
    let other = container(&[(0x0080_0F12, 0x8012)], &[patch(0x0800_1250, 0x8012, 0, 96, 1)]);
    let mine = container(
        &[(0x00A2_0F10, 0xA210), (CPU, 0xA212)],
        &[patch(0x0a20_102e, 0xA210, 0, 96, 2), patch(ID, 0xA212, 0, 128, 3), patch(0x0a50_0011, 0xA500, 0, 80, 4)],
    );
    let file = [other.clone(), mine.clone()].concat();
    let m = find(&file, CPU).unwrap();
    assert_eq!(m.id, ID);
    assert_eq!(m.container, other.len());
    assert_eq!(m.bytes.len(), 128);
    assert_eq!(m.bytes[100], 3);
    assert_eq!(&file[m.offset..m.offset + 128], m.bytes);
    assert_eq!(m.equiv_id, Some(0xA212));
    assert_eq!(m.proc_rev_id, 0xA212);
    assert_eq!(m.sha256, sha256(m.bytes));
}

#[test]
fn last_match_in_the_container_wins() {
    let file = container(&[(CPU, 0xA212)], &[patch(ID, 0xA212, 0, 96, 1), patch(ID, 0xA212, 0, 96, 2)]);
    assert_eq!(find(&file, CPU).unwrap().bytes[90], 2);
}

#[test]
fn refuses_files_without_a_patch_for_this_cpu() {
    assert_eq!(no_patch(find(&[], CPU)), "end of file");
    assert_eq!(no_patch(find(&[0x44, 0x4d, 0x41, 0, 0, 0, 0, 0, 0, 0, 0, 0], CPU)), "truncated container header");
    assert_eq!(no_patch(find(b"not a microcode container", CPU)), "no container magic");
    // Another stepping only.
    let file = container(&[(0x00A2_0F10, 0xA210)], &[patch(0x0a20_102e, 0xA210, 0, 96, 0)]);
    assert_eq!(no_patch(find(&file, CPU)), "end of file");
    // A patch whose ID names this CPU but whose equivalence ID names another family.
    let file = container(&[], &[patch(ID, 0x8012, 0, 96, 0)]);
    assert_eq!(no_patch(find(&file, CPU)), "end of file");
    // Trailing bytes that are not a container.
    let mut file = container(&[], &[patch(0x0a20_102e, 0xA210, 0, 96, 0)]);
    file.extend(b"garbage after the container");
    assert_eq!(no_patch(find(&file, CPU)), "no container magic");
}

#[test]
fn refuses_truncated_and_malformed_sections() {
    // Equivalence table longer than the file.
    let mut file = container(&[(CPU, 0xA212)], &[]);
    file[8..12].copy_from_slice(&4096u32.to_le_bytes());
    assert_eq!(no_patch(find(&file, CPU)), "truncated equivalence table");
    // Patch section longer than the file: it ends the container, and what
    // follows is not a container.
    let mut file = container(&[(CPU, 0xA212)], &[patch(ID, 0xA212, 0, 96, 0)]);
    let n = file.len();
    file.truncate(n - 1);
    assert_eq!(no_patch(find(&file, CPU)), "no container magic");
    // Patch shorter than its header.
    let file = container(&[(CPU, 0xA212)], &[vec![0u8; 32]]);
    assert_eq!(no_patch(find(&file, CPU)), "no container magic");
    // Chipset-specific code ends the container before the matching patch.
    let file = container(&[(CPU, 0xA212)], &[patch(0x0a20_102e, 0xA210, 7, 96, 0), patch(ID, 0xA212, 0, 96, 0)]);
    assert_eq!(no_patch(find(&file, CPU)), "no container magic");
    // A malformed section does not hide a match found before it.
    let file = container(&[(CPU, 0xA212)], &[patch(ID, 0xA212, 0, 96, 0), patch(0x0a20_102e, 0xA210, 7, 96, 0)]);
    assert_eq!(find(&file, CPU).unwrap().id, ID);
}

#[test]
fn verify_requires_the_known_digest_and_size() {
    let file = container(&[(CPU, 0xA212)], &[patch(ID, 0xA212, 0, 96, 0)]);
    let m = find(&file, CPU).unwrap();
    assert_eq!(verify(&m), Err(Refusal::DigestMismatch { id: ID }));
    let file = container(&[], &[patch(0x0a20_1210, 0xA212, 0, 96, 0)]);
    let m = find(&file, CPU).unwrap();
    assert_eq!(verify(&m), Err(Refusal::UnknownDigest { id: 0x0a20_1210 }));
    let file = container(&[], &[patch(ID, 0xA212, 0, PATCH_MAX + 4, 0)]);
    let m = find(&file, CPU).unwrap();
    assert_eq!(verify(&m), Err(Refusal::TooLarge { id: ID, size: PATCH_MAX + 4 }));
}

/// A newc cpio member, padded to four bytes.
fn cpio(name: &str, data: &[u8]) -> Vec<u8> {
    let mut v = format!(
        "070701{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
        0, 0o100644, 0, 0, 1, 0, data.len(), 0, 0, 0, 0, name.len() + 1, 0
    )
    .into_bytes();
    v.extend(name.as_bytes());
    v.push(0);
    while v.len() % 4 != 0 {
        v.push(0);
    }
    v.extend(data);
    while v.len() % 4 != 0 {
        v.push(0);
    }
    v
}

#[test]
fn early_cpio_walk() {
    let name = "kernel/x86/microcode/AuthenticAMD.bin";
    let mut initrd = [cpio("kernel", b""), cpio("kernel/x86/microcode/GenuineIntel.bin", b"intel"), cpio("TRAILER!!!", b"")].concat();
    initrd.extend([0u8; 512]);
    initrd.extend([cpio("kernel/x86/microcode", b""), cpio(name, b"amd ucode"), cpio("TRAILER!!!", b"")].concat());
    initrd.extend([0x28, 0xb5, 0x2f, 0xfd]); // a compressed archive follows
    assert_eq!(early_cpio_member(&initrd, name), Some(&b"amd ucode"[..]));
    assert_eq!(early_cpio_member(&initrd, "kernel/x86/microcode/GenuineIntel.bin"), Some(&b"intel"[..]));
    assert_eq!(early_cpio_member(&initrd, "missing"), None);
    assert_eq!(early_cpio_member(&initrd[..200], name), None);
}

/// A file of `size` bytes, handed out at most `chunk` bytes per read.
fn reader(size: usize, chunk: usize) -> impl FnMut(&mut [u8]) -> Option<usize> {
    let mut at = 0usize;
    move |dst: &mut [u8]| {
        let n = chunk.min(dst.len()).min(size - at);
        for (i, b) in dst[..n].iter_mut().enumerate() {
            *b = ((at + i) % 251) as u8;
        }
        at += n;
        Some(n)
    }
}

#[test]
fn read_all_takes_a_file_exactly_as_long_as_the_buffer() {
    const MAX: usize = 512 * 1024;
    let mut buf = vec![0u8; MAX];
    for chunk in [MAX, 4096, 1000] {
        assert_eq!(read_all(&mut buf, reader(MAX, chunk)), Ok(MAX), "chunk {}", chunk);
        assert!(buf.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8));
        assert_eq!(read_all(&mut buf, reader(MAX + 1, chunk)), Err(ReadError::TooLarge), "chunk {}", chunk);
    }
    assert_eq!(read_all(&mut buf, reader(MAX - 1, 4096)), Ok(MAX - 1));
    assert_eq!(read_all(&mut buf, reader(0, 4096)), Ok(0));
}

#[test]
fn read_all_refuses_failed_and_overlong_reads() {
    let mut buf = vec![0u8; 64];
    let mut calls = 0;
    let failing = |dst: &mut [u8]| {
        calls += 1;
        if calls == 1 { Some(dst.len() / 2) } else { None }
    };
    assert_eq!(read_all(&mut buf, failing), Err(ReadError::Read));
    let overlong = |dst: &mut [u8]| Some(dst.len() + 1);
    assert_eq!(read_all(&mut buf, overlong), Err(ReadError::Read));
}

#[test]
fn the_size_limit_takes_exactly_512_kib() {
    assert!(fits(524_288));
    assert!(!fits(524_289));
    assert_eq!(FILE_MAX, 524_288);
    // The firmware's reader refuses the same lengths.
    let mut buf = vec![0u8; FILE_MAX];
    for len in [524_288usize, 524_289] {
        let mut left = len;
        let r = read_all(&mut buf, |dst| {
            let n = left.min(dst.len());
            left -= n;
            Some(n)
        });
        assert_eq!(r.is_ok(), fits(len), "{}", len);
    }
}

#[test]
fn only_a_missing_file_lets_the_run_stay_complete() {
    const DEVICE_ERROR: usize = 0x8000_0000_0000_0007;
    const VOLUME_CORRUPTED: usize = 0x8000_0000_0000_000A;
    const ACCESS_DENIED: usize = 0x8000_0000_0000_000F;
    assert_eq!(FileError::open(EFI_NOT_FOUND), FileError::Absent);
    assert!(!FileError::open(EFI_NOT_FOUND).incomplete());
    for s in [DEVICE_ERROR, VOLUME_CORRUPTED, ACCESS_DENIED] {
        let e = FileError::open(s);
        assert!(matches!(e, FileError::Io(_, st) if st == s), "{:#x}", s);
        assert!(e.incomplete(), "{:#x}", s);
        assert!(e.to_string().contains(&format!("{:#x}", s)), "the report keeps the status");
    }
    assert!(FileError::Io("reading the file", DEVICE_ERROR).incomplete(), "a failed read");
    assert!(!FileError::TooLarge.incomplete(), "a file refused for its size");
}

const OLD: u32 = 0x0a20_1205;

fn loaded(firmware: u32, before: u32) -> Core {
    Core { firmware: Some(firmware), before: Some(before), written: Written::Accepted, after: Some(ID), failed: false }
}

/// The boot processor, its SMT sibling (which already reads the new
/// level when its turn comes) and another core, all loaded.
fn good() -> [Core; 3] {
    [loaded(OLD, OLD), loaded(OLD, ID), loaded(OLD, OLD)]
}

#[test]
fn write_rules_follow_linux() {
    assert!(boot_writes(OLD, ID));
    assert!(!boot_writes(ID, ID), "the boot processor needs a real increase");
    assert!(second_writes(OLD, ID));
    assert!(second_writes(ID, ID), "a sibling at the same level is written too");
    assert!(!second_writes(ID + 1, ID));
}

#[test]
fn uniform_needs_every_level_read_and_equal() {
    assert_eq!(uniform(&[Some(OLD), Some(OLD), Some(OLD)]), Some(OLD));
    assert_eq!(uniform(&[Some(OLD)]), Some(OLD));
    assert_eq!(uniform(&[Some(OLD), None, Some(OLD)]), None);
    assert_eq!(uniform(&[None, Some(OLD)]), None);
    assert_eq!(uniform(&[Some(OLD), Some(ID)]), None);
    assert_eq!(uniform(&[]), None);
}

#[test]
fn phase2_runs_when_every_processor_loaded() {
    assert_eq!(decide(&good(), ID), Decision::Phase2);
    assert_eq!(decide(&good()[..1], ID), Decision::Phase2, "no second processor");
}

/// Nothing written anywhere: every level reads as before phase 1.
fn untouched(level: u32) -> [Core; 3] {
    let c = Core { firmware: Some(level), before: Some(level), written: Written::NotTried, after: None, failed: false };
    [c, c, c]
}

#[test]
fn phase2_refused_for_a_sibling_that_only_reads_back_the_level() {
    // The boot processor's load took, so a sibling left unwritten is a
    // partial update, not a clean refusal.
    let mut c = good();
    c[1].written = Written::NotNewer;
    assert_eq!(decide(&c, ID), Decision::Partial);
    c[1].written = Written::NotTried;
    assert_eq!(decide(&c, ID), Decision::Partial);
    c[1].written = Written::Refused;
    assert_eq!(decide(&c, ID), Decision::Partial);
}

#[test]
fn phase2_refused_without_a_real_increase_on_the_boot_processor() {
    // Phase 1 already ran on the patch: nothing written, nothing changed.
    let mut c = untouched(ID);
    c[0].written = Written::NotNewer;
    assert_eq!(decide(&c, ID), Decision::Refused, "phase 1 already ran on the patch");
    // The level rose between the snapshot and the write, without a write.
    let mut c = untouched(OLD);
    c[0].before = Some(ID);
    c[0].written = Written::NotNewer;
    assert_eq!(decide(&c, ID), Decision::Partial, "level rose between snapshot and write");
    // The boot processor's write raised #GP: nothing changed.
    let mut c = untouched(OLD);
    c[0].written = Written::Refused;
    c[0].after = Some(OLD);
    assert_eq!(decide(&c, ID), Decision::Refused);
}

#[test]
fn a_clean_refusal_changes_no_level() {
    // As in guest boot 4: the write is accepted and ignored, and the level
    // reads back unchanged; no second processor is written.
    let mut c = untouched(OLD);
    c[0].written = Written::Accepted;
    c[0].after = Some(OLD);
    assert_eq!(decide(&c, ID), Decision::Refused);
    for k in 0..3 {
        assert_eq!(change(&c[k]), Change::Unchanged, "core {}", k);
    }
}

#[test]
fn a_partial_load_is_not_a_refusal() {
    // The boot processor and its sibling changed; the third core refused.
    let mut c = good();
    c[2].written = Written::Refused;
    c[2].after = Some(OLD);
    assert_eq!(decide(&c, ID), Decision::Partial);
    assert_eq!(change(&c[0]), Change::Changed);
    assert_eq!(change(&c[1]), Change::Changed, "read the new level before its own write");
    assert_eq!(change(&c[2]), Change::Unchanged);
}

#[test]
fn an_unreadable_level_after_an_accepted_write_is_uncertain() {
    let mut c = untouched(OLD);
    c[0].written = Written::Accepted;
    c[0].after = None;
    assert_eq!(change(&c[0]), Change::Uncertain);
    assert_eq!(decide(&c, ID), Decision::Partial);
}

#[test]
fn phase2_refused_unless_phase1_levels_were_uniform_and_read() {
    // The load is gated on uniform levels, so these records only arise
    // from a fault; any accepted write still makes them partial.
    let mut c = good();
    c[2].firmware = Some(OLD - 1);
    assert_eq!(decide(&c, ID), Decision::Partial);
    let mut c = good();
    c[1].firmware = None;
    assert_eq!(decide(&c, ID), Decision::Partial);
    let mut c = untouched(OLD);
    c[2].firmware = Some(OLD - 1);
    c[2].before = Some(OLD - 1);
    assert_eq!(decide(&c, ID), Decision::Refused, "nothing written");
}

#[test]
fn phase2_refused_unless_every_processor_reads_back_the_patch() {
    for k in 0..3 {
        let mut c = good();
        c[k].after = Some(OLD);
        assert_eq!(decide(&c, ID), Decision::Partial, "core {}", k);
        c[k].after = None;
        assert_eq!(decide(&c, ID), Decision::Partial, "core {}", k);
    }
}

#[test]
fn an_execution_error_makes_the_run_incomplete() {
    for k in 0..3 {
        let mut c = good();
        c[k].failed = true;
        assert_eq!(decide(&c, ID), Decision::Failed, "core {}", k);
        c[k].written = Written::NotTried;
        c[k].after = None;
        assert_eq!(decide(&c, ID), Decision::Failed, "core {}", k);
    }
    assert_eq!(decide(&[], ID), Decision::Failed);
}
