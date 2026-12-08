//! AMD microcode files for the boundary probe's loader (R25): the early
//! cpio archive at the start of a Linux initrd, the microcode container
//! format, and SHA-256. Safe code only, without `std`, so that `probe.rs`
//! and the native `ucode_tool.rs` and `ucode_test.rs` share it.
//!
//! The container scan follows Linux v7.3,
//! `arch/x86/kernel/cpu/microcode/amd.c` (`scan_containers`,
//! `parse_container`, `verify_patch`, `mc_patch_matches`), for family 17h
//! and later, where a patch matches by its patch ID and the equivalence
//! table is not consulted. Two departures: every length is bounds-checked
//! (Linux skips the equivalence-table checks on Zen), and a patch is
//! accepted only if its SHA-256 is in `KNOWN`, which Linux requires only
//! on CPUs and revisions affected by the signature weakness (this one is).

/// "DMA\0" read as a little-endian word.
pub const MAGIC: u32 = 0x0041_4d44;
const CONTAINER_HDR: usize = 12;
const SECTION_HDR: usize = 8;
const EQUIV_ENTRY: usize = 16;
/// `struct microcode_header_amd`.
pub const PATCH_HDR: usize = 64;
/// The probe's patch buffer: two pages.
pub const PATCH_MAX: usize = 8192;

/// Patch SHA-256 digests the loader accepts, copied from Linux v7.3,
/// `arch/x86/kernel/cpu/microcode/amd_shas.c`. Only the TSA revision for
/// the workstation's Ryzen 7 5800X3D (CPUID 0x00A20F12).
pub const KNOWN: [(u32, [u8; 32]); 1] = [(
    0x0a20_1211,
    [
        0x69, 0xa1, 0x17, 0xec, 0xd0, 0xf6, 0x6c, 0x95, 0xe2, 0x1e, 0xc5, 0x59, 0x1a, 0x52, 0x0a, 0x27,
        0xc4, 0xed, 0xd5, 0x59, 0x1f, 0xbf, 0x00, 0xff, 0x08, 0x88, 0xb5, 0xe1, 0x12, 0xb6, 0xcc, 0x27,
    ],
)];

fn le16(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// The CPU family of a CPUID Fn0000_0001 EAX value.
pub fn family(eax: u32) -> u32 {
    let base = (eax >> 8) & 0xF;
    if base == 0xF { base + ((eax >> 20) & 0xFF) } else { base }
}

/// The CPUID Fn0000_0001 EAX value a Zen patch ID names (Linux v7.3,
/// `ucode_rev_to_cpuid`): stepping in bits 8-11, model 12-15, extended
/// model 20-23, extended family 24-31; the base family is 0xF.
pub fn cpuid_of_patch(id: u32) -> u32 {
    let stepping = (id >> 8) & 0xF;
    let model = (id >> 12) & 0xF;
    let ext_model = (id >> 20) & 0xF;
    let ext_fam = (id >> 24) & 0xFF;
    stepping | (model << 4) | (0xF << 8) | (ext_model << 16) | (ext_fam << 20)
}

/// A patch for this CPU, as found in the file.
#[derive(Clone, Copy)]
pub struct Patch<'a> {
    /// Offset of the container that holds it.
    pub container: usize,
    /// Offset of the patch itself (its header), which the loader is given.
    pub offset: usize,
    pub bytes: &'a [u8],
    pub id: u32,
    /// The header's `data_code`, a date as hexadecimal digits mmddyyyy.
    pub date: u32,
    /// The header's `processor_rev_id`, an equivalence ID.
    pub proc_rev_id: u16,
    /// This CPU's entry in the container's equivalence table, if any:
    /// its equivalence ID. Reported only; Zen does not use it.
    pub equiv_id: Option<u16>,
    pub sha256: [u8; 32],
}

/// Why no patch is loaded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    /// The scan ended without a patch for this CPU: after `containers`
    /// containers and `patches` patch sections, at offset `at`, because
    /// of `why`.
    NoPatch { containers: u32, patches: u32, at: usize, why: &'static str },
    /// The patch is larger than the loader's buffer.
    TooLarge { id: u32, size: usize },
    /// The patch's SHA-256 is not in `KNOWN` for its ID.
    UnknownDigest { id: u32 },
    DigestMismatch { id: u32 },
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Refusal::NoPatch { containers, patches, at, why } => write!(
                f,
                "no patch for this CPU: scanned {} containers and {} patch sections, stopped at offset {} ({})",
                containers, patches, at, why
            ),
            Refusal::TooLarge { id, size } => {
                write!(f, "patch {:#010x} is {} bytes, more than the loader's {}", id, size, PATCH_MAX)
            }
            Refusal::UnknownDigest { id } => write!(f, "patch {:#010x} has no known SHA-256 digest", id),
            Refusal::DigestMismatch { id } => write!(f, "patch {:#010x} does not match its known SHA-256 digest", id),
        }
    }
}

/// Scans the containers in `file` for the patch for the CPU whose CPUID
/// Fn0000_0001 EAX is `cpu`. As in Linux, the last matching patch of the
/// first container that holds one wins, and a malformed patch section
/// ends its container.
pub fn find(file: &[u8], cpu: u32) -> Result<Patch<'_>, Refusal> {
    let fam = family(cpu);
    let (mut containers, mut patches) = (0u32, 0u32);
    let mut at = 0usize;
    let stop = |containers, patches, at, why| Err(Refusal::NoPatch { containers, patches, at, why });
    loop {
        if at == file.len() {
            return stop(containers, patches, at, "end of file");
        }
        if file.len() - at <= CONTAINER_HDR {
            return stop(containers, patches, at, "truncated container header");
        }
        if le32(file, at) != Some(MAGIC) {
            return stop(containers, patches, at, "no container magic");
        }
        let start = at;
        let table_len = le32(file, at + 8).unwrap_or(0) as usize;
        if table_len > file.len() - at - CONTAINER_HDR {
            return stop(containers, patches, at, "truncated equivalence table");
        }
        containers += 1;
        let mut equiv_id = None;
        let table = &file[at + CONTAINER_HDR..at + CONTAINER_HDR + table_len];
        for e in table.chunks_exact(EQUIV_ENTRY) {
            if le32(e, 0) == Some(cpu) {
                equiv_id = le16(e, 12);
            }
        }
        at += CONTAINER_HDR + table_len;
        let mut found = None;
        // Patch sections until one is not a patch (the next container's
        // magic, or an end) or is malformed.
        while at < file.len() {
            let Some(1) = le32(file, at) else { break };
            let Some(size) = le32(file, at + 4).map(|s| s as usize) else { break };
            if size < PATCH_HDR || size > file.len() - at - SECTION_HDR {
                break;
            }
            let p = at + SECTION_HDR;
            let bytes = &file[p..p + size];
            patches += 1;
            let nb = le32(bytes, 16).unwrap_or(0);
            let sb = le32(bytes, 20).unwrap_or(0);
            if nb != 0 || sb != 0 {
                break; // chipset-specific code: Linux ends the container
            }
            let proc_rev_id = le16(bytes, 24).unwrap_or(0);
            let id = le32(bytes, 4).unwrap_or(0);
            if 0xF + (proc_rev_id as u32 >> 12) == fam && cpuid_of_patch(id) == cpu {
                found = Some(Patch {
                    container: start,
                    offset: p,
                    bytes,
                    id,
                    date: le32(bytes, 0).unwrap_or(0),
                    proc_rev_id,
                    equiv_id,
                    sha256: sha256(bytes),
                });
            }
            at = p + size;
        }
        if let Some(m) = found {
            return Ok(m);
        }
    }
}

/// Accepts the patch only if it fits the loader's buffer and its SHA-256
/// is the one `KNOWN` lists for its ID.
pub fn verify(m: &Patch<'_>) -> Result<(), Refusal> {
    if m.bytes.len() > PATCH_MAX {
        return Err(Refusal::TooLarge { id: m.id, size: m.bytes.len() });
    }
    match KNOWN.iter().find(|(id, _)| *id == m.id) {
        None => Err(Refusal::UnknownDigest { id: m.id }),
        Some((_, d)) if *d != m.sha256 => Err(Refusal::DigestMismatch { id: m.id }),
        Some(_) => Ok(()),
    }
}

// ----------------------------------------------------------------------
// The early cpio archives at the start of a Linux initrd
// ----------------------------------------------------------------------

/// The member `name` of the uncompressed "newc" cpio archives at the start
/// of `initrd`, where Linux finds early microcode
/// (`kernel/x86/microcode/AuthenticAMD.bin`). Archives follow one another,
/// padded with zero bytes; the walk stops at the first non-cpio data,
/// which is normally the compressed main archive.
pub fn early_cpio_member<'a>(initrd: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let hex = |b: &[u8]| -> Option<usize> {
        let mut v = 0usize;
        for &c in b {
            v = v * 16 + (c as char).to_digit(16)? as usize;
        }
        Some(v)
    };
    let mut at = 0usize;
    loop {
        while initrd.get(at) == Some(&0) {
            at += 1;
        }
        let h = initrd.get(at..at + 110)?;
        if &h[..6] != b"070701" {
            return None;
        }
        let size = hex(&h[54..62])?;
        let namesize = hex(&h[94..102])?;
        let n = initrd.get(at + 110..at + 110 + namesize.checked_sub(1)?)?;
        let body = (at + 110 + namesize + 3) & !3;
        let data = initrd.get(body..body.checked_add(size)?)?;
        if n == name.as_bytes() {
            return Some(data);
        }
        at = (body + size + 3) & !3;
    }
}

// ----------------------------------------------------------------------
// SHA-256 (FIPS 180-4)
// ----------------------------------------------------------------------

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn compress(h: &mut [u32; 8], block: &[u8]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let mut v = *h;
    for i in 0..64 {
        let [a, b, c, d, e, f, g, hh] = v;
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        v = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
    }
    for (x, y) in h.iter_mut().zip(v) {
        *x = x.wrapping_add(y);
    }
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut blocks = data.chunks_exact(64);
    for b in &mut blocks {
        compress(&mut h, b);
    }
    let rem = blocks.remainder();
    let mut last = [0u8; 128];
    last[..rem.len()].copy_from_slice(rem);
    last[rem.len()] = 0x80;
    let n = if rem.len() < 56 { 64 } else { 128 };
    last[n - 8..n].copy_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for b in last[..n].chunks_exact(64) {
        compress(&mut h, b);
    }
    let mut out = [0u8; 32];
    for (i, w) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&w.to_be_bytes());
    }
    out
}

/// Lower-case hexadecimal, for digests in reports.
pub struct Hex<'a>(pub &'a [u8]);
impl core::fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for b in self.0 {
            write!(f, "{:02x}", b)?;
        }
        Ok(())
    }
}

/// Why the microcode file could not be read whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReadError {
    /// The firmware's read failed, or reported more bytes than asked for.
    Read,
    /// The file is longer than the buffer.
    TooLarge,
}

/// The largest microcode file the probe reads: its buffer's size.
pub const FILE_MAX: usize = 512 * 1024;

/// Whether a file of `len` bytes fits the probe's buffer; the host
/// preflight applies the same limit.
pub fn fits(len: usize) -> bool {
    len <= FILE_MAX
}

/// `EFI_NOT_FOUND` (UEFI 2.10, appendix D): the only status from opening
/// the microcode file that means the optional file is absent.
pub const EFI_NOT_FOUND: usize = 0x8000_0000_0000_000E;

/// Why the probe has no microcode file to parse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FileError {
    /// The volume has no such file. Phase 1 runs alone, and the run can
    /// still be complete.
    Absent,
    /// A firmware call failed: what was being done, and the status it
    /// returned (0 if it returned none). The run is incomplete.
    Io(&'static str, usize),
    /// The file is longer than the probe's buffer: a refusal of the file,
    /// as for a patch that is missing or has the wrong digest.
    TooLarge,
}

impl FileError {
    /// Opening the file returned the non-zero `status`.
    pub fn open(status: usize) -> FileError {
        if status == EFI_NOT_FOUND { FileError::Absent } else { FileError::Io("opening the file", status) }
    }

    /// Whether the run is incomplete, even if phase 1 completes.
    pub fn incomplete(&self) -> bool {
        matches!(self, FileError::Io(..))
    }
}

impl core::fmt::Display for FileError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            FileError::Absent => write!(f, "no microcode file on the boot volume"),
            FileError::Io(what, 0) => write!(f, "{} failed", what),
            FileError::Io(what, s) => write!(f, "{} failed (EFI status {:#x})", what, s),
            FileError::TooLarge => write!(f, "microcode file larger than the probe's 512 KiB buffer"),
        }
    }
}

/// Reads a file into `buf` through `read`, which fills the start of the
/// slice it is given and returns how many bytes it wrote (0 at the end of
/// the file) or `None` on an error. A file exactly as long as `buf` is
/// accepted: once `buf` is full, one more byte is asked for in a separate
/// buffer, and only a byte that arrives makes the file too large.
pub fn read_all(buf: &mut [u8], mut read: impl FnMut(&mut [u8]) -> Option<usize>) -> Result<usize, ReadError> {
    let mut len = 0usize;
    loop {
        if len == buf.len() {
            let mut extra = [0u8; 1];
            return match read(&mut extra) {
                None => Err(ReadError::Read),
                Some(0) => Ok(len),
                Some(_) => Err(ReadError::TooLarge),
            };
        }
        let room = buf.len() - len;
        match read(&mut buf[len..]) {
            None => return Err(ReadError::Read),
            Some(0) => return Ok(len),
            Some(n) if n > room => return Err(ReadError::Read),
            Some(n) => len += n,
        }
    }
}

// ----------------------------------------------------------------------
// The load and the decision on phase 2
// ----------------------------------------------------------------------

/// Whether the boot processor is given the patch: only if its level is
/// lower than the patch ID. Phase 1 must have run on an older revision,
/// or the two phases compare nothing.
pub fn boot_writes(level: u32, id: u32) -> bool {
    level < id
}

/// Whether a second processor is given the patch, once the boot
/// processor's load has taken: also at the same level, because an SMT
/// sibling can read back the new level before it has applied the patch
/// itself (Linux v7.3, `load_ucode_amd_bsp` and `apply_microcode_amd`,
/// which skip a patch only if the level is higher).
pub fn second_writes(level: u32, id: u32) -> bool {
    level <= id
}

/// The levels all processors read before phase 1, if every one was read
/// and they agree.
pub fn uniform(levels: &[Option<u32>]) -> Option<u32> {
    let first = (*levels.first()?)?;
    levels.iter().all(|l| *l == Some(first)).then_some(first)
}

/// What happened to one processor's patch level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Written {
    /// Not attempted: the level could not be read, the processor was not
    /// reached, or the boot processor's load did not take.
    NotTried,
    /// The level was too high for a write (`boot_writes`, `second_writes`).
    NotNewer,
    /// `PATCH_LOADER` accepted the write.
    Accepted,
    /// `PATCH_LOADER` raised #GP, and the probe recovered.
    Refused,
}

/// One processor's record of the load. The boot processor comes first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Core {
    /// The level read before phase 1, while nothing had been written.
    pub firmware: Option<u32>,
    /// The level read just before the write.
    pub before: Option<u32>,
    pub written: Written,
    /// The level read just after the write.
    pub after: Option<u32>,
    /// The probe's code could not run there, or the CPU did not go back
    /// to the firmware as it was: an execution error, not a refusal.
    pub failed: bool,
}

impl Core {
    pub const fn new() -> Core {
        Core { firmware: None, before: None, written: Written::NotTried, after: None, failed: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Decision {
    /// Every processor the probe uses now runs the patch.
    Phase2,
    /// The CPU or the policy declined the load and no processor's level
    /// changed; phase 1 stands alone.
    Refused,
    /// Phase 2 cannot run, but a processor's level changed, or a write was
    /// accepted and its result could not be read: the processors may
    /// disagree until the next reset. The run is incomplete.
    Partial,
    /// The load could not be carried out; the run is incomplete.
    Failed,
}

/// What one processor's record shows about its level after the load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Every level read equals the one read before phase 1.
    Unchanged,
    /// A level read before or after the write differs from the one read
    /// before phase 1.
    Changed,
    /// The write was accepted, but the level after it, or before phase 1,
    /// could not be read.
    Uncertain,
}

pub fn change(c: &Core) -> Change {
    let moved = |l: Option<u32>| matches!(l, Some(l) if c.firmware != Some(l));
    if moved(c.before) || moved(c.after) {
        Change::Changed
    } else if c.written == Written::Accepted && (c.after.is_none() || c.firmware.is_none()) {
        Change::Uncertain
    } else {
        Change::Unchanged
    }
}

/// Whether phase 2 may run. `cores` holds the boot processor first, then
/// one entry for every second processor the probe measures. Phase 2 runs
/// only if all of them read the same level before phase 1, the boot
/// processor's level rose from below the patch, and every processor
/// accepted the write and reads back `id`. Otherwise a run in which any
/// processor's level changed, or may have, is `Partial`; only one in
/// which nothing changed is a clean `Refused`.
pub fn decide(cores: &[Core], id: u32) -> Decision {
    if cores.iter().any(|c| c.failed) {
        return Decision::Failed;
    }
    let Some(boot) = cores.first() else { return Decision::Failed };
    let levels_ok = match boot.firmware {
        Some(f) => boot_writes(f, id) && cores.iter().all(|c| c.firmware == Some(f)),
        None => false,
    };
    let loaded = cores.iter().all(|c| c.written == Written::Accepted && c.after == Some(id));
    let boot_rose = matches!(boot.before, Some(b) if boot_writes(b, id));
    if levels_ok && loaded && boot_rose {
        Decision::Phase2
    } else if cores.iter().any(|c| change(c) != Change::Unchanged) {
        Decision::Partial
    } else {
        Decision::Refused
    }
}
