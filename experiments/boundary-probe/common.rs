//! Code shared by `probe.rs` (the UEFI kernel) and `native.rs` (the Windows
//! cross-check): the capability check, the component calls, statistics and
//! fixed-point formatting. It uses no `unsafe`, no `std` and no floats, so
//! both builds run exactly the same check and the same arithmetic.

use core::fmt::{self, Write};
use core::hint::black_box;

// ---------------------------------------------------------------------------
// Capability check
// ---------------------------------------------------------------------------

pub const KIND_NULL: u8 = 0;
pub const KIND_ENDPOINT: u8 = 1;
pub const KIND_FRAME: u8 = 2;

pub const RIGHT_READ: u8 = 1;
pub const RIGHT_WRITE: u8 = 2;
pub const RIGHT_GRANT: u8 = 4;

/// One capability slot. The layout follows the capability model's `Cap`
/// (`experiments/capability-model/capabilities.rs`): an object, a badge, an
/// identity and a parent for revocation, a kind and rights. 32 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Slot {
    pub object: u64,
    pub badge: u64,
    pub id: u32,
    pub parent: u32,
    pub kind: u8,
    pub rights: u8,
    pub pad: [u8; 6],
}

pub const EMPTY_SLOT: Slot =
    Slot { object: 0, badge: 0, id: 0, parent: 0, kind: KIND_NULL, rights: 0, pad: [0; 6] };

pub const SLOTS: usize = 64;
/// The slot the measured system calls name: an endpoint with Read and Write.
pub const TEST_SLOT: u64 = 5;
/// The rights the measured system calls ask for.
pub const TEST_RIGHTS: u64 = (RIGHT_READ | RIGHT_WRITE) as u64;

pub const ERR_SLOT: u64 = u64::MAX;
pub const ERR_KIND: u64 = u64::MAX - 1;
pub const ERR_RIGHTS: u64 = u64::MAX - 2;

/// Fills a capability space at run time, so that the optimizer cannot fold
/// the lookup into constants.
pub fn fill_table(table: &mut [Slot], seed: u64) {
    for (i, s) in table.iter_mut().enumerate() {
        let i64 = i as u64;
        *s = Slot {
            object: 0x1000_0000 + i64 * 0x40 + (seed & 0xF),
            badge: i64 ^ seed,
            id: i as u32 + 1,
            parent: 0,
            kind: match i % 3 { 0 => KIND_FRAME, 1 => KIND_NULL, _ => KIND_ENDPOINT },
            rights: (i % 8) as u8,
            pad: [0; 6],
        };
    }
    table[TEST_SLOT as usize].kind = KIND_ENDPOINT;
    table[TEST_SLOT as usize].rights = RIGHT_READ | RIGHT_WRITE;
}

/// The check the handoff names: index a slot, compare the object kind, mask
/// the rights. Returns the object, or an error code.
#[inline]
pub fn cap_check(table: &[Slot], slot: u64, need: u64) -> u64 {
    let Some(s) = table.get(slot as usize) else { return ERR_SLOT };
    if s.kind != KIND_ENDPOINT {
        return ERR_KIND;
    }
    if (s.rights as u64) & need != need {
        return ERR_RIGHTS;
    }
    s.object
}

/// The same lookup as `cap_check` without the kind and rights tests: index
/// a slot and return its object. `cap_check` minus this is the cost of the
/// tests alone.
#[inline]
pub fn cap_lookup(table: &[Slot], slot: u64, _need: u64) -> u64 {
    let Some(s) = table.get(slot as usize) else { return ERR_SLOT };
    s.object
}

/// The paired system call body. Call 0 returns without a check, call 1 runs
/// the capability check; everything else on the path is shared.
#[inline]
pub fn syscall_body(table: &[Slot], nr: u64, a0: u64, a1: u64) -> u64 {
    match nr {
        0 => a0 ^ a1,
        1 => cap_check(table, a0, a1),
        _ => ERR_SLOT,
    }
}

// ---------------------------------------------------------------------------
// Calls into another component in the same address space
// ---------------------------------------------------------------------------

#[inline(never)]
pub fn component_call(x: u64) -> u64 {
    x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(7)
}

pub trait Component {
    fn call(&self, x: u64) -> u64;
}

pub struct Comp(pub u64);

impl Component for Comp {
    /// The same body as `component_call` and the inlined loop, so that the
    /// call rows differ only in how the body is reached.
    #[inline(never)]
    fn call(&self, x: u64) -> u64 {
        x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(7)
    }
}

pub trait Clock {
    /// Time-stamp counter read that opens a timed interval: earlier
    /// instructions finish before the read, later ones wait for it.
    fn start() -> u64;
    /// Time-stamp counter read that closes a timed interval: earlier
    /// instructions finish before the read.
    fn end() -> u64;
}

pub const CALLS_PER_BLOCK: u64 = 1000;

#[derive(Clone, Copy)]
pub enum CallKind {
    /// The loop alone, with the callee's arithmetic inlined.
    Inline,
    Direct,
    Indirect,
    Dyn,
    /// An indirect call to the slot lookup alone, the baseline for
    /// `CapCheck`: the same chain, index and load, without the tests.
    Lookup,
    /// An indirect call to the capability check, as a component boundary
    /// that checks a capability in user space would make.
    CapCheck,
}

/// Times blocks of `CALLS_PER_BLOCK` dependent calls; each sample is one
/// block's ticks.
pub fn time_calls<C: Clock>(out: &mut [u32], kind: CallKind, table: &[Slot]) -> u64 {
    let mut x = black_box(1u64);
    // black_box on the pointer itself, so that the optimizer cannot see
    // which function or vtable it holds.
    let f = black_box(component_call as fn(u64) -> u64);
    let comp = Comp(black_box(3));
    let c = black_box(&comp as &dyn Component);
    let check = black_box(cap_check as fn(&[Slot], u64, u64) -> u64);
    let lookup = black_box(cap_lookup as fn(&[Slot], u64, u64) -> u64);
    for o in out.iter_mut() {
        let t0 = C::start();
        match kind {
            CallKind::Inline => {
                for _ in 0..CALLS_PER_BLOCK {
                    x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(7);
                }
            }
            CallKind::Direct => {
                for _ in 0..CALLS_PER_BLOCK {
                    x = component_call(x);
                }
            }
            CallKind::Indirect => {
                for _ in 0..CALLS_PER_BLOCK {
                    x = f(x);
                }
            }
            CallKind::Dyn => {
                for _ in 0..CALLS_PER_BLOCK {
                    x = c.call(x);
                }
            }
            CallKind::Lookup => {
                for _ in 0..CALLS_PER_BLOCK {
                    // The same chain as `CapCheck` below.
                    x = lookup(table, TEST_SLOT + (x == 0) as u64, TEST_RIGHTS);
                }
            }
            CallKind::CapCheck => {
                for _ in 0..CALLS_PER_BLOCK {
                    // The slot depends on the previous result (x is never
                    // zero), so the checks form a chain like the calls.
                    x = check(table, TEST_SLOT + (x == 0) as u64, TEST_RIGHTS);
                }
            }
        }
        let t1 = C::end();
        *o = (t1 - t0) as u32;
    }
    x
}

// ---------------------------------------------------------------------------
// Statistics
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
pub struct Summary {
    pub n: usize,
    pub min: u64,
    pub p50: u64,
    pub p90: u64,
    pub p99: u64,
    pub p999: u64,
    pub max: u64,
    /// Mean times 1000.
    pub mean_x1000: u64,
}

/// Sorts the samples in place and summarizes them.
pub fn summarize(s: &mut [u32]) -> Summary {
    if s.is_empty() {
        return Summary::default();
    }
    let sum: u64 = s.iter().map(|&v| v as u64).sum();
    s.sort_unstable();
    let n = s.len();
    let at = |permille: usize| s[(n - 1) * permille / 1000] as u64;
    Summary {
        n,
        min: s[0] as u64,
        p50: at(500),
        p90: at(900),
        p99: at(990),
        p999: at(999),
        max: s[n - 1] as u64,
        mean_x1000: sum * 1000 / n as u64,
    }
}

/// Ticks times 1000, shown as nanoseconds with two decimals.
pub struct Ns {
    pub ticks_x1000: u64,
    pub tsc_hz: u64,
}

impl fmt::Display for Ns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.tsc_hz == 0 {
            return write!(f, "?");
        }
        let ns_x100 = (self.ticks_x1000 as u128 * 100_000_000) / self.tsc_hz as u128;
        write!(f, "{}.{:02}", ns_x100 / 100, ns_x100 % 100)
    }
}

pub fn ns(ticks: u64, tsc_hz: u64) -> Ns {
    Ns { ticks_x1000: ticks * 1000, tsc_hz }
}

pub fn ns_x1000(ticks_x1000: u64, tsc_hz: u64) -> Ns {
    Ns { ticks_x1000, tsc_hz }
}

/// A signed difference in ticks times 1000, shown as nanoseconds.
pub struct NsDiff {
    pub ticks_x1000: i64,
    pub tsc_hz: u64,
}

impl fmt::Display for NsDiff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.ticks_x1000 < 0 { "-" } else { "+" };
        write!(f, "{}{}", sign, ns_x1000(self.ticks_x1000.unsigned_abs(), self.tsc_hz))
    }
}

/// One result line: per-sample ticks and nanoseconds, with `per` operations
/// in each sample (1 for per-operation samples, a block size for blocks).
pub fn report_line<W: Write>(w: &mut W, name: &str, s: &Summary, per: u64, tsc_hz: u64) -> fmt::Result {
    let p = |v: u64| ns_x1000(v * 1000 / per, tsc_hz);
    writeln!(
        w,
        "{:<34} n={:<7} per op ns: min {} p50 {} p90 {} p99 {} p99.9 {} max {} mean {} | p50 ticks/op {}.{:03}",
        name,
        s.n,
        p(s.min),
        p(s.p50),
        p(s.p90),
        p(s.p99),
        p(s.p999),
        p(s.max),
        ns_x1000(s.mean_x1000 / per, tsc_hz),
        s.p50 / per,
        (s.p50 * 1000 / per) % 1000,
    )
}

/// Splits interleaved samples (even, odd) into two halves of `out`.
pub fn deinterleave(src: &[u32], even: &mut [u32], odd: &mut [u32]) -> usize {
    let n = (src.len() / 2).min(even.len()).min(odd.len());
    for i in 0..n {
        even[i] = src[2 * i];
        odd[i] = src[2 * i + 1];
    }
    n
}

/// Paired comparison of two interleaved series: the median of the per-pair
/// differences (odd minus even), in ticks times 1000 per operation, and the
/// share of pairs in which the odd sample was larger, in per mille.
pub fn paired_diff(src: &[u32], scratch: &mut [i64], per: u64) -> (i64, u64) {
    let n = (src.len() / 2).min(scratch.len());
    let mut larger = 0u64;
    for i in 0..n {
        let d = src[2 * i + 1] as i64 - src[2 * i] as i64;
        if d > 0 {
            larger += 1;
        }
        scratch[i] = d;
    }
    let sc = &mut scratch[..n];
    sc.sort_unstable();
    let med = if n == 0 { 0 } else { sc[n / 2] };
    (med * 1000 / per as i64, if n == 0 { 0 } else { larger * 1000 / n as u64 })
}

/// A fixed-capacity text buffer for the report.
pub struct TextBuf<'a> {
    pub buf: &'a mut [u8],
    pub len: usize,
}

impl Write for TextBuf<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let b = s.as_bytes();
        let room = self.buf.len() - self.len;
        let n = b.len().min(room);
        self.buf[self.len..self.len + n].copy_from_slice(&b[..n]);
        self.len += n;
        if n < b.len() { Err(fmt::Error) } else { Ok(()) }
    }
}
