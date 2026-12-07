# Boundary probe (R05, R06)

On the workstation's Ryzen 7 5800X3D, what does each of these cost? A call
into another component in the same address space, a system call round trip,
an address-space switch with and without PCID, and a message between two
cores through shared memory. Which of them can be crossed on every request,
and which only once per batch? And what does one capability lookup and
rights check add to the same system call?

The [handoff](../../handoff.md#next-step) asked for this step because the
owner's
[decision on two application paths](../../decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)
waits for it, and because the isolation research could only quote other
machines' baselines
([comparison](../../research/isolation/research.md#comparison-of-the-rust-systems)).
The verdict is in the
[isolation candidates](../../research/isolation/application.md#boundary-probe-r05-r06).

## What runs

- `probe.rs`, `probe_hw.rs` and its four `probe_hw_*.rs` children form a small
  UEFI application. The firmware loads it, and it then takes one CPU over:
  its own GDT, TSS, interrupt table, page tables and `SYSCALL` registers, with
  interrupts off. It runs user code in ring 3 in two address spaces, A and B,
  measures, gives the CPU back to the firmware and prints the report. All
  `unsafe` code is in module `hw` (`probe_hw.rs` and its children); `probe.rs`
  denies `unsafe` and holds the measurement plan.
- `native.rs` is the cross-check, an ordinary Windows program on the same
  machine.
- `common.rs` is shared by both: the capability check, the component
  calls, the statistics and the formatting. Both builds therefore run the
  same check and the same arithmetic.

Each row of the report is a series of samples. A sample opens with
`lfence; rdtsc; lfence` and closes with `lfence; rdtsc`, so earlier
instructions finish before each read and later ones wait for the opening
read. That ordering holds where LFENCE is dispatch serializing (AMD64
Architecture Programmer's Manual vol. 2, rev. 3.38, section 7.6.4, p. 207;
RDTSC itself is not serializing, section 13.2.4, p. 408). The report
prints CPUID Fn8000_0021 EAX bit 2, "LFENCE always dispatch serializing";
it is clear on this machine, in the guest and in Windows alike, so the
ordering rests on the hypervisor or Windows enabling dispatch
serialization, which was not checked. The reads carry no `nomem` option,
so each is also a compiler barrier for memory accesses.

Single-operation series keep 100,000 samples after 10,000 discarded ones.
Block series time 16, 64 or 1,000 operations per sample, because on this
machine successive TSC reads differ in steps of 34 ticks (10 ns), and an
empty interval measures 20 ns at the median. Single operations are
therefore resolved only to about 10 ns and include the empty interval.
Block rows give medians to a fraction of a nanosecond, and single rows
give the tails.

| Row | What one operation is |
| --- | --- |
| Calls | A dependent call to an `#[inline(never)]` function, directly, through a function pointer, or through a trait object; all three run the same body as the inlined loop. Then an indirect call to the slot lookup alone (index the table and return the object), and to the capability check, which adds the kind and rights tests to that lookup. Blocks of 1,000 in ring 0. |
| System call | Ring 3 `syscall`, the kernel switches to its own stack, calls a Rust dispatcher and returns with `sysretq`. Call 0 returns at once. Call 1 runs the capability check. |
| Capability check | Index a 64-slot table of 32-byte slots, compare the object kind, mask the rights, return the object (`cap_check` in `common.rs`). In the disassembled probe before the review fixes, the checked call ran 15 instructions after the dispatcher's branch on the call number, with three loads from the table; the unchecked call ran 5. |
| Software interrupt | Ring 3 `int 0x80`, a handler that only returns with `iretq`. |
| Thread switch | Ring 3 thread A makes system call 2. The kernel saves A's instruction pointer, stack and six callee-saved registers, loads B's and returns into B. B makes the same call back. One operation is the round trip, two switches. In "same space" both threads run in space A; in "other space" B runs in space B and each switch loads CR3. The two spaces map the same physical code, stack and data pages. |
| CR3 load | Ring 0, PCID off: load the other space's CR3, then read one word in each of k user pages (k = 0, 1, 8, 32, 128), against the same reads without the switch. Kernel pages are global, so only user translations are flushed. Blocks of 16. |
| Cross-core request and reply | Two cache lines, `PING` and `PONG`, each 64-byte aligned. The measuring core writes a sequence number to `PING` and spins on `PONG`; the other core spins on `PING` and writes the number to `PONG`. One operation is the round trip. A single line passed back and forth was not measured. |
| Windows rows | `NtTestAlert` as a null system call; an event round trip (`SignalObjectAndWait`) between two threads pinned to one logical processor, in one process or in two. |

The paired measurement alternates call 0 and call 1, and in block form
alternates blocks of 64 calls of each, within one run. It reports each
half, the median and mean of the per-pair differences, and the share of
pairs in which the check was slower. Every call checks the same slot,
which stays in the cache, and every check succeeds.

### Handing the CPU back

The probe returns the CPU in the state the firmware left it, and a run
counts as complete only if it did:

- **Task register.** `take` saves the firmware's task register, and
  `release` clears the busy bit of the firmware's TSS descriptor and
  loads it again before interrupts come back. A firmware without a task
  register (selector 0, which LTR cannot load) keeps the probe's TSS in
  the register; the probe then counts the firmware's interrupt gates that
  use an interrupt-stack-table entry, which would need a TSS, and treats
  any such gate as a failed handover. QEMU's firmware had no task register
  and no such gate, so the restore path for a nonzero selector has not
  run.
- **Global translations.** Both handovers clear CR4.PGE, load the incoming
  page tables, then set PGE as the incoming owner had it, so no global
  translation of either side survives the switch. This work is outside
  the timed loops.
- **Second processor.** Each cross-core series starts the other processor
  through the firmware's MP services without blocking, then waits up to
  one second for the firmware's completion event and closes it, before
  the next series. A firmware status that refuses the start is printed
  with its code.
- **Exit status.** The report ends with `== done ==` and the probe exits
  with code 0x10 (QEMU exit 33) only if every series ran and the handover
  succeeded; otherwise it prints `== incomplete ==` and exits with 0x11
  (QEMU exit 35). `run-vm.ps1` waits for QEMU to end, also after a
  timeout, and succeeds only on exit 33. On 2026-12-06 a build with a
  planted takeover failure printed `incomplete`, QEMU exited with 35 and
  the launcher failed
  ([report](results/2026-12-06-r2-vm-planted-failure.txt)); the plant was
  then removed.
- **SMT sibling (native).** `native.rs` measures from the first logical
  processor of the second core and adds the sibling row only if that core
  has a second logical processor.

## Hardware and software

The [workstation](../../environment.md): Ryzen 7 5800X3D (family 0x19,
model 0x21, stepping 2), 32 GiB DDR4, Windows 11 Home build 26300 with
virtualization-based security and memory integrity (HVCI) running. TSC
3.3937 GHz against `QueryPerformanceCounter`, and 3.3939 GHz against the
guest firmware's 100 ms stall. Windows numbers logical processors so that
2k and 2k+1 share a core.

- rustc 1.99.1 (58cf8f9c3 2026-10-13), targets `x86_64-unknown-uefi` and
  `x86_64-pc-windows-msvc`, edition 2024, `-C opt-level=3`, single-file
  builds, no crates.
- QEMU 11.1.0 (v11.1.0-12130-ge470268ff4) with the WHPX accelerator,
  `-machine q35 -cpu host -smp 2 -m 256`, QEMU's bundled
  `edk2-x86_64-code.fd`, the probe on a read-only FAT drive, no network.
  The guest reports the hypervisor vendor `Microsoft Hv`, no PCID and no
  invariant-TSC bit; `-cpu host,+pcid` is refused with "host doesn't
  support requested feature".

## Command

From this directory in PowerShell. `build.ps1` refuses every `rustc` call
below 5,000 MB of free memory, as the shared host requires. `run-vm.ps1`
boots the probe and succeeds only if the probe completes (QEMU exit 33).

```powershell
.\build.ps1
.\run-vm.ps1 -Out build\vm-run1.txt
.\build\native.exe > build\native-run1.txt
```

The same `BOOTX64.EFI` boots on bare metal from a FAT-formatted USB stick
at `EFI\BOOT\BOOTX64.EFI`. There it prints to the screen and writes
`boundary-probe.txt` to the stick. That boot needs Secure Boot off or the
image enrolled; see
[the bare-metal run](#bare-metal-run-on-2026-12-07).

**Build identifiers.** Two builds of the same source differ only in the
PE header's time stamp and the debug record, so a build is identified by
the SHA-256 of its `.text` section. `llvm-objcopy` comes with the rustup
component `llvm-tools`:

```powershell
llvm-objcopy --dump-section .text=build\text.bin build\esp\EFI\BOOT\BOOTX64.EFI build\discard.efi
(Get-FileHash build\text.bin).Hash
```

| Source | Build | `.text` SHA-256 |
| --- | --- | --- |
| Commit `c8665a3`, probe before the split of `probe_hw.rs` ("old") | `BOOTX64.EFI` | `f81512d0e68a99c3d9b97010d290b86a1e5f448624ab0dfa69a00ddeaab5f18e` |
| Commit `a6090ba`, after the split ("new") | `BOOTX64.EFI` | `01eaaf60ad49bb064baf1cbdacf80beeb56c6e68c94e640e9e7ba62fdef62153` |
| This revision, with the review fixes | `BOOTX64.EFI` | `c721282b9018d55f7d5cdedb05b08c3e8070c7d180123c29150cc62a7f991296` |
| This revision, with the review fixes | `native.exe` | `0792fa170dc3d6171d352a448413ad42e9c830f0295248498272688b1f85d176` |

The identifiers were computed from rebuilds on 2026-12-06 after the runs.
The binaries that ran in the old/new comparison were not kept, so that
they match these rebuilds is an *inference* from the same source and
compiler.

## Results on 2026-12-06

The probe with the review fixes ran six VM boots and three native runs
between 21:08:24 and 21:09:01: VM and native alternating three times, then
three more VM boots. Before each run the host had 5,900–8,700 MB free and
a processor load of 5–18 %. The reports are in [`results/`](results/)
(`2026-12-06-r2-*`), with the firmware's boot lines and terminal escapes
removed.

The table gives medians per operation from block rows, with the range
over runs, and means where they differ by more than about 0.5 ns. Two runs
are kept apart: native run 2 ran every row slower at once (calls by up to
1.5 times, `NtTestAlert` by 15 %; cause not observed), and VM boot 4 ran
its system-call blocks at 27–28 ns instead of 20.7. VM boots 1 and 2 ran in
the slow state described [below](#across-boots-and-builds).

| Boundary | VM (probe), six boots | Windows (native), runs 1 and 3 | Scope |
| --- | --- | --- | --- |
| Inlined body, the loop alone | 0.92 ns | 0.92 ns | Both |
| Direct call | 1.14 ns | 1.14 ns | Both |
| Call through a function pointer | 1.13 ns (1.60 in boot 6) | 1.13 ns | Both; layout-sensitive |
| Trait-object call | 1.13–1.14 ns | 1.36 ns | Both; layout-sensitive |
| Indirect call to the slot lookup | 1.59 ns (1.98 in boot 5) | 1.59 ns | Both |
| Indirect call to the capability check | 1.92–1.98 ns | 2.22 ns | Both |
| System call round trip, minimal kernel | 20.66 ns; mean 20.66–21.61 | — | Guest |
| Same call with the capability check | 21.44 ns; paired difference +0.78 ns median, +0.55 to +0.91 ns mean, check slower in 96.9–99.6 % of pairs (boot 4: +1.25 ns, 74.4 %) | the dispatcher body alone: +0.46 ns median, +0.44 ns mean, 99.9 % | Guest; same hot slot |
| `int 0x80` + `iretq` round trip | 76.7–77.5 ns | — | Guest |
| Thread switch round trip, same space | 41.5 ns; mean 41.7–42.3 | — | Guest |
| Thread switch round trip, other space (2 CR3 loads, PCID off) | 182.8–186.6 ns, mean 185.1–191.8; slow boots 197.5 ns, mean 198.1–198.3 | — | Guest; varies between boots |
| CR3 load alone, ring 0, PCID off | 42.0 ns (43.2 in boot 1); mean 42.3–43.7 | — | Guest |
| Read k pages after the switch, k = 1 / 8 / 32 / 128 | 56.4–58.9 / 67.0 / 104.6–124.0 / 234.8–243.6 ns; slow boots 63.2–63.9 / 75.8 / 146.5–147.8 / 321.2–328.1 ns | — | Guest; varies between boots |
| Read k pages without a switch, k = 1 / 8 / 32 / 128 | 1.9 / 4.4 / 12.5 / 65.1–65.7 ns | — | Guest; varies between batches (below) |
| PCID on, keeping or flushing the TLB | not measured: WHPX hides PCID, and on bare metal the CPU reports none | — | — |
| Cross-core request and reply, other core | 90.9–91.1 ns (98.6 in boot 2) | 83.7–91.9 ns over three cores; mean 84.4–92.4 (run 2: up to 95.6) | Native; VM checks the mechanism |
| The same, SMT sibling | — | 39.6 ns; mean 39.9 (run 2: 40.1) | Native |
| Windows null system call (`NtTestAlert`) | — | 291.95 ns; mean 292.8–293.3 (run 2: 334.5) | Production reference |
| Windows event round trip, one logical processor, one process | — | 1,743 ns; mean 1,759–1,771 | Production reference |
| The same across two processes | — | 1,944 ns; mean 1,961–1,992 | Production reference |

Single-operation rows put the round trip to another core at 100–110 ns
median and the sibling at 50 ns natively, and the VM's at 110 ns, each
including the 20 ns empty interval. Their 99th percentiles stay within
10–30 ns of the median; their maxima reach microseconds, probably when the
host interrupted a thread (*inference*). The single-operation system-call
pair cannot resolve the check: both halves have a 40 ns median, and the
check was slower in only 26–30 % of pairs.

Derived from the table:

- **A call costs about 0.2 ns over the inlined body** when all three
  kinds run the same body. The trait-object call took 1.36 ns natively and
  1.13 ns in the VM, and single boots or runs moved other call rows by up
  to 0.5 ns; at this scale code placement matters more than the kind of
  call ([below](#across-boots-and-builds)).
- **The kind and rights tests cost 0.3–0.6 ns over the lookup alone.** In
  a chain of dependent indirect calls, the check minus the lookup is
  0.33–0.39 ns in the VM and 0.63 ns natively. In a system call the whole
  check, lookup included, adds +0.78 ns at the median and +0.55 to
  +0.91 ns on average. Both figures hold for one slot that stays in the
  cache and a check that always succeeds; a cold table or a deeper
  capability space costs more.
- **Loading CR3 costs about 140–160 ns per round trip in the probe's
  switch path.** That is the other-space round trip minus the same-space
  one, 182.8–197.5 − 41.5 ns: two CR3 loads at about 42 ns each, and the
  refills of the few user pages the loop touches (code, stack, sample
  page). After a switch, the first page read costs 13–15 ns more than
  without the switch, and further pages about 2.6 ns each at k = 8,
  1.6 at 32 and 1.0 at 128 (slow boots: 19, 3.7, 2.9 and 1.7 ns).
- **Windows spends 200 ns more per round trip when the two threads are in
  different processes** (1,944 against 1,743 ns). That includes whatever
  Windows does on a process switch besides loading CR3.
- **Windows' null system call costs 14 times the probe's** (292 against
  20.7 ns). The probe's path has no speculative-execution mitigations and
  does almost nothing; the gap is not analysed further here.

### What the review fixes changed

The earlier runs of the day (below) had a start read without the trailing
LFENCE, timer reads declared `nomem`, a trait method and a check row whose
bodies differed from the inlined loop, and no lookup row. Against the
nine normal earlier boots, the fixes moved the block medians by about
0.3 ns or less: the system call from 20.34–20.66 to 20.66 ns and the
paired check from +0.62 to +0.78 ns. The function-pointer and
trait-object calls, whose bodies changed, fell from 1.35 (1.58) to
1.13 ns in the VM.
The empty interval rose from 10 to 20 ns, which moves single-operation
medians, not block medians.

One row moved for another reason. Reading 128 pages without a switch took
65.1–65.7 ns in all six boots, against 37.6–38.2 ns in the nine normal
earlier boots and 69.5 ns in the two slow ones. The timed loop's machine
code is the same in both builds instruction for instruction, apart from
the LFENCE after the opening read, which is outside the loop and costs at
most a few nanoseconds per 16-operation sample (*finding*, from the
disassembly of `c8665a3` and this revision). So the change comes from the
state of the host, not from the fix. Which state, and why it held for the
whole batch, was not observed.

### Across boots and builds

Before the review fixes, eleven VM boots ran the same day: three at
18:13 beside three native runs, one at about 18:17 after `probe.rs` was
split into two files, one at 19:01 after `probe_hw.rs` was split into
five, and six between 19:01:04 and 19:02:35 alternating the old build
(`c8665a3`) and the new one (`a6090ba`), back to back with the same
settings. Both splits moved code without changing it. The timed machine
code of the old and the new build is identical instruction for
instruction: the system-call dispatcher, the timed call chains, the CR3
and cross-core loops, the user-mode run and the assembly. Inlining
differs only in untimed code (sorting, report formatting, page-table
setup), and with it the addresses of code and data. Free memory on the
host was 5,100–5,800 MB and its processor load about 9 % during the
alternating boots. Every non-timing value and every row label matched.

| Row (VM, before the fixes) | Nine normal boots | Two slow boots |
| --- | --- | --- |
| Trait-object call | 1.35 ns old build, 1.58 ns new build | 1.58 ns |
| Thread switch round trip, other space, block of 64 | 182.2–204.7 ns; mean 182.9–207.0 | 196.3–197.5 ns; mean 202.0–215.6 |
| CR3 switch, then read 1 / 8 / 32 / 128 pages (ring 0) | 55.7–59.5 / 60.7–70.8 / 89.5–110.2 / 187.8–229.8 ns | 62.6 / 74.5 / 136.5–138.4 / 293.0–293.7 ns |
| Read 128 pages, no switch (ring 0) | 37.6–38.2 ns | 69.5 ns |
| Every other block row | within 0.2 ns of the 18:13 runs, except cross-core (90.9–102.2 ns) and `int 0x80` (65.7–81.6 ns) | the same |

- **Code layout moves call rows** (*finding*). The trait-object call took
  1.58 ns in every boot of the new build and 1.35 ns in every boot of the
  old one, with the same instructions. Which alignment or predictor
  effect does it was not examined. After the fixes, single boots moved
  the function-pointer and lookup rows by 0.4–0.5 ns in the same way.
- **Some boots run in a slow state** (*finding*). In two of the eleven
  boots before the fixes (the first at 19:01 and the fourth of the six,
  both of the new build) and in two of the six after them (boots 1 and
  2), every row that switches address spaces was slower at once, by up to
  1.4 times, and no row without a switch was, except the 128-page read
  before the fixes. The other two new-build boots before the fixes were
  normal, so the layout does not fix the state. *Observation:* boots 1
  and 2 after the fixes started with 5,900–6,000 MB free on the host and
  boots 3 to 6 with 8,600–8,700 MB; the slow boots before the fixes had
  5,100–5,800 MB, like the normal ones of that batch. *Guess:* the state
  depends on how the host backs the guest's memory in that boot, such as
  4 KiB instead of 2 MiB pages under the nested page tables, or where the
  buffers lie physically. Neither is visible from inside the guest, and no
  host setting was changed to test it.
- The widest normal values before the fixes, 204.7 ns for the
  other-space block and the check slower in only 85.8 % of pairs, come
  from one boot of the old build whose single-operation rows were noisy
  too (*inference:* other activity on the host during that boot).

The address-space rows are therefore given as a range over boots, and a
build is compared with another only in alternating boots.

## The verdict's threshold and workload

The owner had set no threshold for "cheap enough". This session chose one
on 2026-12-06 and the orchestration session accepted it as a reversible
choice. The measurements do not depend on it.

- **Threshold:** a boundary is cheap enough to cross on every request if
  the crossing costs at most 1 % of the CPU time budgeted per request.
- **Workload:** 4 KiB random reads at the WD_BLACK SN850's rated rate,
  about one million per second, served by one core: a budget of 1 µs per
  request, of which 1 % is 10 ns. This is a demanding case for the
  storage path, not one of the owner's three kinds of application. WD
  rates the 1 TB model at up to 1,000,000 4 KiB random-read IOPS
  ([data sheet, reseller copy](https://cdn.blueally.com/hdstorageworks/datasheets/internal-storage/data-sheet-wd-black-sn850-nvme-ssd.pdf));
  reviews measured 742,000 to 921,000
  ([StorageReview](https://www.storagereview.com/review/wd_black-sn850-nvme-pcie-4-0-ssd-review),
  [KitGuru](https://www.kitguru.net/components/ssd-drives/simon-crisp/wd-black-sn850-1tb-ssd-review/14/),
  [TweakTown](https://www.tweaktown.com/reviews/9664/wd-black-sn850-1tb-nvme-2-ssd/)).
  It was not measured here.
- **Break-even rate:** for any other workload, a crossing that costs c
  takes 1 % of one core at 0.01 / c crossings per second.

The budget uses the mean, because a sustained rate pays for the slow
samples too; the median is the typical latency of one crossing. Both are
elapsed time on the measuring core. A cross-core round trip also keeps
the other core spinning, and a host can deschedule a vCPU, so CPU
occupancy can exceed the elapsed time shown.

| Crossing | Median (typical) | Mean (sustained) | Share of 1 µs | Break-even rate per core |
| --- | --- | --- | --- | --- |
| Capability check in a system call (hot slot) | +0.78 ns | +0.55 to +0.91 ns | 0.06–0.09 % | 11–18 million/s |
| Same-space call | 1.13–1.36 ns | 1.13–1.40 ns | 0.1 % | 7–9 million/s |
| System call, minimal kernel (guest) | 20.66 ns | 20.66–21.61 ns | 2.1–2.2 % | 460,000–480,000/s |
| Thread switch round trip, same space (guest) | 41.5 ns | 41.7–42.3 ns | 4.2 % | 240,000/s |
| Cross-core request and reply, other core (native) | 83.7–91.9 ns | 84.4–92.4 ns | 8.4–9.2 % | 108,000–118,000/s |
| Address-space round trip, PCID off (guest, 17 boots) | 182.2–204.7 ns | 182.9–215.6 ns | 18–22 % | 46,000–55,000/s |
| Windows null system call | 291.95 ns | 292.8–293.3 ns | 29 % | 34,000/s |

At one million requests per second on one core, only calls and the
capability check fit on every request. A system call in this guest's
minimal kernel needs about three requests per crossing, a round trip to a
server in another address space about nineteen to twenty-two, and a
cross-core round trip about nine (or an asynchronous design that does not
wait for the reply). These figures hold for this guest and these paths;
see the limits.

## Limits

- **A guest result for this working set.** The probe ran under WHPX, and
  Windows itself runs as the root partition of Hyper-V, because
  virtualization-based security is on. No run varied virtualization or
  mitigations in a matched comparison, so the guest figures are not
  bounds on bare metal in either direction, nor on a kernel with
  speculative-execution mitigations. The two address spaces map the same
  physical code, stack and data pages, so the address-space rows describe
  that small working set, not a switch between processes with their own
  memory. What R25's mitigations change has to be measured; the
  [bare-metal run](#bare-metal-run-on-2026-12-07) gives one boot without
  virtualization.
- **PCID cannot be measured on this machine.** WHPX does not give the
  guest PCID, Windows does not let a user program load CR3, and on bare
  metal the CPU reports no PCID
  ([bare-metal run](#bare-metal-run-on-2026-12-07)).
- **Timer ordering not confirmed on this machine.** The fences order the
  TSC reads only if LFENCE is dispatch serializing, and the CPU does not
  report that it always is (see [what runs](#what-runs)). *Inference:*
  the empty interval doubled when the trailing LFENCE was added, which
  fits a serializing LFENCE.
- **The second vCPU's placement is the host's.** The VM's cross-core rows
  do not say which host cores ran the two vCPUs, so they check the
  mechanism only. The native rows pin each thread to a logical processor
  and are the cross-core result. Both measure a two-line request and
  reply, not one line passed back and forth.
- **TSC steps.** Single operations are resolved to 10 ns and include a
  20 ns empty interval. The medians in the tables come from block rows.
- **Turbo and load.** The core clock is not fixed; the TSC runs at a
  constant 3.39 GHz while the cores boost, so nanoseconds are the
  comparable unit, not core cycles. Other lanes on the shared host were
  running during the runs (load 5–18 %); they show in the maxima and
  probably in the slow native run (*inference*).
- **Boot-to-boot state and code layout.** Rows that switch address spaces
  vary between boots of the same binary by up to 1.4 times, all at once,
  and the 128-page read varied by 1.7 times between batches; code
  placement alone moves call rows by 0.2–0.5 ns
  ([across boots and builds](#across-boots-and-builds)). One boot or one
  build of a row is therefore not its value.
- **The handover's restore path is partly untested.** Neither QEMU's firmware
  nor the workstation's ASUS firmware had a task register, so restoring
  a nonzero one has not run.
- **The paths are minimal.** The probe's system call has no argument
  copying, no scheduler and no capability space walk beyond one table.
  Its thread switch saves six registers, not a full context. Its
  capability table is flat; seL4 walks a tree of CNodes. The results give
  the cost of the hardware crossing and of one hot check, not of a
  kernel's whole path.
- **The workload is a choice, not a measurement.** Whether the owner's
  selected applications (games, local inference, builds) cross often
  enough for these costs to matter has not been measured.

## Bare-metal run on 2026-12-07

The owner booted the stick on the workstation at about 11:06 and the
probe ran to `== done ==`. Its report is
[`results/2026-12-07-baremetal-1.txt`](results/2026-12-07-baremetal-1.txt),
copied unchanged from `PROBE` (written 11:06:40). The same session then
booted Ubuntu 26.04.1 (Linux 7.0.0-30) from the stick and ran
`collect.sh`; its output is in
[`results/2026-12-07-linux-check/`](results/2026-12-07-linux-check/),
with USB serial numbers, the NIC's MAC address and device serial number,
and a filesystem UUID replaced by `<masked>`.
One boot of one build, and other lanes' work was stopped by the reboot.

**Conditions.** Secure Boot off (`mokutil`), SMT on, no hypervisor
(the CPUID hypervisor bit is clear). The firmware loaded microcode
`0x0a201205`, which the probe ran on: Linux reports "Updated early from:
0x0a201205" to `0x0a201211`, the TSA revision. The probe loads none,
so its run had the older revision. The TSC runs at 3.394 GHz, as in the
guest.

**The CPU reports no PCID.** CPUID leaf 1 ECX bit 17 is clear on bare
metal, and Linux, booted without `nopcid`, lists `invpcid` but not
`pcid` in `/proc/cpuinfo`. So the probe skipped both PCID sections.
*Observed:* on this workstation, with this firmware and microcode, a
kernel cannot set `CR4.PCIDE`, and every CR3 load drops the non-global
translations. The PCID-off rows are therefore the address-space cost
this machine has, not a lower bound waiting for PCID. Why the 5800X3D
reports INVPCID without PCID was not looked up in AMD's documentation.

**Firmware handover.** The ASUS firmware, like QEMU's, had no task
register (selector 0) and no interrupt gate using an IST stack. The
restore path for a nonzero task register is still untested.

| Boundary | Bare metal, one boot (median; mean) | Guest, six boots (from the table above) |
| --- | --- | --- |
| Indirect call to the capability check | 1.92 ns | 1.92–1.98 ns |
| System call round trip, minimal kernel | 20.34 ns; mean 20.39 | 20.66 ns; mean 20.66–21.61 |
| Same call with the capability check | 21.44 ns; paired difference +0.93 ns median, +1.01 ns mean, check slower in 100 % of pairs | 21.44 ns; +0.55 to +0.91 ns mean |
| `int 0x80` + `iretq` round trip | 74.34 ns | 76.7–77.5 ns |
| Thread switch round trip, same space | 41.47 ns; mean 41.55 | 41.5 ns |
| Thread switch round trip, other space (PCID off) | 163.40 ns; mean 160.35 | 182.8–198.3 ns |
| CR3 load alone, ring 0 | 41.9 ns | 42.0 ns |
| Read k pages after the switch, k = 1 / 8 / 32 / 128 | 48.2 / 55.7 / 95.8 / 196.6 ns | 56.4–58.9 / 67.0 / 104.6–124.0 / 234.8–243.6 ns |
| Read k pages without a switch, k = 1 / 8 / 32 / 128 | 1.9 / 4.4 / 12.5 / 65.7 ns | 1.9 / 4.4 / 12.5 / 65.1–65.7 ns |
| Cross-core request and reply, other core (cpu 2) | 79.66 ns; mean 80.35 | native Windows 83.7–91.9 ns |
| The same, SMT sibling (cpu 1) | 42.88 ns; mean 43.54 | native Windows 39.6 ns |

Calls, the system call and the CR3 load itself match the guest. What
differs is the refill after the switch: on bare metal, reading pages
after a CR3 load costs about 20–40 ns less than in the guest's normal
boots, and the address-space round trip is about 20–35 ns cheaper.
*Inference:* the guest's extra cost is nested paging, which makes each
TLB refill walk two sets of tables. One boot cannot show the
boot-to-boot spread that the guest had (up to 1.4 times), so the
bare-metal row is a single sample of it.

**Against the yardstick** (1 % of a 1 µs request, the
[threshold above](#the-verdicts-threshold-and-workload)): the
address-space round trip at a mean of 160.35 ns is 16 % of the budget,
breaks even at about 62,000 crossings per second per core, and needs
about sixteen requests per crossing at a million requests per second.
It stays a per-batch boundary. The system call (2.0 %) and the
cross-core round trip (8.0 %) keep their earlier verdicts. All of this
is without the mitigations R25 requires.

**Device check (I15).** From `lspci -vvv` and `/sys/kernel/iommu_groups`
under Linux, with the AMD IOMMU on and interrupt remapping enabled:

| Device | IOMMU group | Shares it with | FLR | ATS / PASID |
| --- | --- | --- | --- | --- |
| WD_BLACK SN850 (`01:00.0`) | 14 | nothing | yes | no capability |
| RTX 3070 Ti (`07:00.0`) | 16 | its HD Audio function `07:00.1` | yes | no capability |
| Intel I225-V (`06:00.0`) | 15 | chipset USB `02:00.0`, chipset SATA `02:00.1`, the chipset switch's upstream port and three downstream ports | yes | no capability |
| CPU USB controller (`09:00.3`) | 20 | nothing | — | — |

The CPU root ports `00:01.1`, `00:01.2` and `00:03.1` have ACS with
source validation, request and completion redirect, and upstream
forwarding enabled. The B550 chipset's switch ports (`02:00.2`,
`03:00.0`, `03:08.0`, `03:09.0`) have no ACS capability, so peer traffic
between devices behind the chipset is not forced through the IOMMU, and
Linux puts all of them in one group. *Observed:* the I225-V cannot get
an ownership unit apart from the chipset's USB and SATA controllers on
this board. Under Linux the stick sat on the CPU's own USB controller
(`09:00.3`, bus 4, SuperSpeed), which is alone in group 20; a later OS
booting from that port would not need the chipset group.

### The boot checklist, as it ran

1. Before the reboot: Secure Boot off, and the orchestration session's
   all-clear.
2. Reboot, press **F8** at the ASUS logo and pick
   "UEFI: VerbatimSTORE N GO PMAP, Partition 1". The firmware lists one
   entry per partition.
3. The probe prints its report and writes `\boundary-probe.txt` to
   `PROBE`, which takes a few seconds. When it returns, this firmware
   opens BIOS Setup; it does not go on to the next boot entry. Leave
   Setup without picking partition 1 again, or the report is
   overwritten by a second run. On 2026-12-07 a second pick from Setup's
   Boot Override went on to Windows and left the report unchanged.
4. Reboot with F8, pick partition 2, "Try or Install Ubuntu", then
   "Try". Open the `BACKUP` drive in the file manager so it mounts, then
   `sudo bash /media/ubuntu/BACKUP/linux-check/collect.sh`. The live
   system's clock runs on UTC, so the folder's name is an hour behind
   the workstation's clock (`2026-12-07-103832` was written at 11:38:32).
5. Back in Windows, copy `boundary-probe.txt` and the dated folder into
   `results/`.

**Stick layout** (prepared 2026-12-07): a Verbatim Store 'n' Go 64 GB,
MBR, three partitions and about 20 GB left free, which the Ubuntu boot
then took for a fourth.

| # | Label | Size | Format | Holds |
| --- | --- | --- | --- | --- |
| 1 | `PROBE` | 1 GB | FAT32 | `EFI\BOOT\BOOTX64.EFI`, `.text` SHA-256 `c721282b…` (the review-fix build above); the report lands here |
| 2 | `LINUXLIVE` | 8 GB | FAT32 | The files of `ubuntu-26.04.1-desktop-amd64.iso` (Linux 7.0), checked against the ISO's `md5sum.txt` |
| 3 | `BACKUP` | 32 GB | NTFS | `linux-check\collect.sh` and its output folders; the owner's backups |
| 4 | — | 18 GB | ext4 | Created by the Ubuntu live system during its first boot on 2026-12-07 in the free space (the partition table showed `sda4` at 6.7 s, mounted read-write at 11.5 s); *inference:* Ubuntu's persistence partition |
