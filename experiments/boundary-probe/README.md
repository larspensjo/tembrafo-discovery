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

Each row of the report is a series of samples, timed with `lfence; rdtsc`
at both ends. Single-operation series keep 100,000 samples after 10,000
discarded ones. Block series time 16, 64 or 1,000 operations per sample,
because on this machine successive TSC reads differ in steps of 34 ticks,
10 ns (the fenced read pair's median, in both the VM and Windows). Single
operations are therefore resolved only to about 10 ns. Block rows give
medians to a fraction of a nanosecond, and single rows give the tails.

| Row | What one operation is |
| --- | --- |
| Calls | A dependent call to an `#[inline(never)]` function, directly, through a function pointer, or through a trait object; or an indirect call to the capability check. Blocks of 1,000 in ring 0. |
| System call | Ring 3 `syscall`, the kernel switches to its own stack, calls a Rust dispatcher and returns with `sysretq`. Call 0 returns at once. Call 1 runs the capability check. |
| Capability check | Index a 64-slot table of 32-byte slots, compare the object kind, mask the rights, return the object (`cap_check` in `common.rs`). In the disassembled probe, the checked call runs 15 instructions after the dispatcher's branch on the call number, with three loads from the table; the unchecked call runs 5. |
| Software interrupt | Ring 3 `int 0x80`, a handler that only returns with `iretq`. |
| Thread switch | Ring 3 thread A makes system call 2. The kernel saves A's instruction pointer, stack and six callee-saved registers, loads B's and returns into B. B makes the same call back. One operation is the round trip, two switches. In "same space" both threads run in space A; in "other space" B runs in space B and each switch loads CR3. |
| CR3 load | Ring 0, PCID off: load the other space's CR3, then read one word in each of k user pages (k = 0, 1, 8, 32, 128), against the same reads without the switch. Kernel pages are global, so only user translations are flushed. Blocks of 16. |
| Cross-core message | One cache line. The measuring core writes a sequence number, the other core spins until it sees it and writes it back. One operation is the round trip; one way is about half. |
| Windows rows | `NtTestAlert` as a null system call; an event round trip (`SignalObjectAndWait`) between two threads pinned to one logical processor, in one process or in two. |

The paired measurement alternates call 0 and call 1, and in block form
alternates blocks of 64 calls of each, within one run. It reports each
half, the median of the per-pair differences and the share of pairs in
which the check was slower.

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
boots the probe and kills QEMU after the timeout if the probe does not exit
by itself (exit code 33 is the probe's own exit).

```powershell
.\build.ps1
.\run-vm.ps1 -Out build\vm-run1.txt
.\build\native.exe > build\native-run1.txt
```

The same `BOOTX64.EFI` boots on bare metal from a FAT-formatted USB stick
at `EFI\BOOT\BOOTX64.EFI`. There it prints to the screen and writes
`boundary-probe.txt` to the stick. That boot needs Secure Boot off or the
image enrolled, and it has not been done; see [limits](#limits).

## Results on 2026-12-06

Three VM runs and three native runs, alternating, between 18:13:09 and
18:13:23, with the host's processor load at 6 to 12 % before each pair.
The table gives the medians per operation, the range over the three runs
where they differ, and the 99th percentile of single operations where a
single row exists. Earlier runs the same day, on builds before the block
rows were added, agree with these except where noted. A fourth VM run at
about 18:17, after `probe.rs` was split into two files without changing
code, matched the block medians of the call, system-call, check and
same-space rows to 0.1 ns. It measured 189.6 ns for the other-space round
trip, 101.6 ns for the cross-core round trip, and 3–10 % more for the
switch-and-read rows; those rows vary between runs by that much. Seven
more VM boots followed after a second split, described
[below](#across-eleven-boots). The reports of all fourteen runs are in
[`results/`](results/), with the firmware's boot lines and terminal
escapes removed.

| Boundary | VM (probe) | Windows (native) | What the VM number is worth |
| --- | --- | --- | --- |
| Inlined body, the loop alone | 0.91 ns | 0.90–0.91 ns | Valid for the Ryzen |
| Direct call | 1.12 ns | 1.13 ns | Valid; layout-sensitive (below) |
| Call through a function pointer | 1.35 ns | 1.12 ns | Valid; layout-sensitive |
| Trait-object call | 1.35 ns (1.58 ns in every boot of the five-file build, [below](#across-eleven-boots)) | 1.35 ns | Valid; layout-sensitive |
| Indirect call to the capability check | 1.91–1.97 ns | 2.03 ns | Valid |
| System call round trip, minimal kernel | 20.34–20.50 ns; single p99 40–130 ns | — | Valid for this path on a guest; bare metal unconfirmed |
| Same call with the capability check | 21.13 ns; paired difference +0.62 ns median, +0.39 to +0.62 ns mean, check slower in 99.7–99.8 % of pairs | the dispatcher body alone: +0.15 ns median, +0.17 to +0.23 ns mean | Valid |
| `int 0x80` + `iretq` round trip | 77.2–77.3 ns | — | Valid for this path on a guest |
| Thread switch round trip, same space | 41.48 ns; single p99 60 ns | — | Valid for this path on a guest |
| Thread switch round trip, other space (2 CR3 loads, PCID off) | 183.29 ns (182.2–204.7 ns over eleven boots); single p99 230–300 ns | — | Upper bound: TLB misses walk nested page tables; varies between boots |
| CR3 load alone, ring 0, PCID off | 42.0 ns (42.6 with the loop, minus 0.6 without the switch) | — | Near-valid; not confirmed on bare metal |
| Refilling translations after the switch | first page +13 ns; then about 2 ns per page at k = 8, 1.4 at 32, 0.9–1.2 at 128 | — | Upper bound, nested paging; 1.4–1.8 times higher in a slow boot |
| PCID on, keeping or flushing the TLB | not measured: WHPX hides PCID | — | — |
| Cross-core round trip, other core | 91.6–96.7 ns (90.9–102.2 ns over eleven boots) | 83.9–93.0 ns (three cores) | VM: functional check; native: valid |
| Cross-core round trip, SMT sibling | — | 38.4–39.0 ns | Native: valid |
| Windows null system call (`NtTestAlert`) | — | 291.6–291.8 ns; single p99 321–331 ns | Production reference |
| Windows event round trip, one logical processor, one process | — | 1,733 ns; p99 1,793–2,865 ns | Production reference |
| The same across two processes | — | 1,944 ns; p99 3,156–3,266 ns | Production reference |

Single-operation cross-core rows put the native round trip at 90–100 ns
median (other cores) and 60 ns (sibling), and the VM's at 100 ns. Their
99th percentiles stay within 10–20 ns of the median. Their maxima reach
tens of microseconds, probably when the host interrupted a thread
(*inference*).

Derived from the table:

- **A call costs 0.2–0.7 ns over the inlined body.** The ordering of
  direct, indirect and trait-object calls swapped between the VM and
  Windows builds, and an earlier probe build measured 2.2 ns for direct
  and indirect calls. At this scale code layout matters more than the
  kind of call: splitting `probe_hw.rs` moved the trait-object call from
  1.35 to 1.58 ns with the timed instructions unchanged
  ([below](#across-eleven-boots)).
- **The capability check adds about 0.6 ns to a system call.** In a chain
  of dependent indirect calls it adds 0.6 ns (VM) to 0.9 ns (Windows); in
  the dispatcher alone, about 0.2 ns. The pairs agree in sign in 99.7 %
  or more of block pairs in every run above. Over eleven boots the median
  difference stayed +0.62 ns; the check was slower in 99.5–99.9 % of
  block pairs in ten boots and in 85.8 % in one noisy boot.
- **Loading CR3 costs about 140 ns per round trip in the probe's
  switch path.** That is 183.3 − 41.5 ns: two CR3 loads at about 42 ns
  each, and the refills of the few user pages the loop touches (code,
  stack, sample page), at least 13 ns for the first page after each
  switch. Over eleven boots the same subtraction gives 141–163 ns.
- **Windows spends 210 ns more per round trip when the two threads are in
  different processes** (1,944 against 1,733 ns). That includes whatever
  Windows does on a process switch besides loading CR3.
- **Windows' null system call costs 14 times the probe's** (292 against
  20.4 ns). The probe's path has no speculative-execution mitigations and
  does almost nothing; the gap is not analysed further here.

### Across eleven boots

After the runs above, `probe_hw.rs` was split into five files without
changing code (the root and four `probe_hw_*.rs` children). The timed
machine code of the old and the new build is identical instruction for
instruction: the system-call dispatcher, the timed call chains, the CR3
and cross-core loops, the user-mode run and the assembly. Inlining
differs only in untimed code (sorting, report formatting, page-table
setup), and with it the addresses of code and data. Between 19:01:04 and
19:02:35 the VM booted the new build once, then the old and the new build
alternately, three times each, back to back with the same settings. Free
memory on the host was 5,100–5,800 MB and its processor load about 9 %.
Every non-timing value (features, counts, the PCID refusal) and every
row label matched the earlier boots.

Two effects showed. Medians per operation, over the four boots above and
the seven new ones:

| Row (VM) | Nine normal boots | Two slow boots |
| --- | --- | --- |
| Trait-object call | 1.35 ns old build, 1.58 ns new build | 1.58 ns |
| Thread switch round trip, other space, block of 64 | 182.2–204.7 ns | 196.3–197.5 ns |
| The same, single operations | 190.3 ns | 200.4 ns |
| CR3 switch, then read 1 / 8 / 32 / 128 pages (ring 0) | 55.7–59.5 / 60.7–70.8 / 89.5–110.2 / 187.8–229.8 ns | 62.6 / 74.5 / 136.5–138.4 / 293.0–293.7 ns |
| Read 128 pages, no switch (ring 0) | 37.6–38.2 ns | 69.5 ns |
| Cross-core round trip, single operations | 100.2 ns | 110.2 ns |
| Every other block row | within 0.2 ns of the runs above, except cross-core (90.9–102.2 ns) and `int 0x80` (65.7–81.6 ns) | the same |

- **Code layout moves the trait-object call** (*finding*). It took
  1.58 ns in every boot of the new build and 1.35 ns in every boot of the
  old one. Its instructions are the same in both, so the placement of
  code alone moves this row by 0.23 ns; which alignment or predictor
  effect does it was not examined.
- **Some boots run in a slow state** (*finding*). In two boots, both of
  the new build (the first at 19:01 and the fourth of the six), every row
  that misses the TLB was slower at once, and no other row was: reading
  128 pages without any switch took 69.5 ns instead of 37.6–38.2. The
  other two boots of the new build were normal, so the layout does not
  fix the state. Whether it makes the state more likely cannot be told:
  if the state does not depend on the build, two slow boots in eleven
  both land on the four new-build boots about one time in nine. Why a boot
  lands in the slow state was not observed. *Guess:* it depends on how
  the host backs the guest's memory in that boot, such as 4 KiB instead
  of 2 MiB pages under the nested page tables, or where the buffers lie
  physically. Neither is visible from inside the guest, and no host
  setting was changed to test it.
- The widest normal values, 204.7 ns for the other-space block and the
  check slower in only 85.8 % of pairs, come from one boot of the old
  build whose single-operation rows were noisy too (*inference:* other
  activity on the host during that boot).

The address-space rows above are therefore given as a range over all
eleven boots, not only over the three runs at 18:13.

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

| Crossing | Cost | Share of 1 µs | Break-even rate per core |
| --- | --- | --- | --- |
| Capability check in a system call | 0.62 ns | 0.06 % | 16 million/s |
| Same-space call | 1.1–1.6 ns (2.2 in one build) | 0.1–0.2 % | 4.5–9 million/s |
| System call, minimal kernel | 20.4 ns | 2.0 % | 490,000/s |
| Thread switch round trip, same space | 41.5 ns | 4.2 % | 240,000/s |
| Cross-core round trip, other core | 84–97 ns | 8–10 % | 100,000–120,000/s |
| Address-space round trip, PCID off (VM, upper bound) | 182–205 ns over eleven boots | 18–20 % | 49,000–55,000/s |
| Windows null system call | 292 ns | 29 % | 34,000/s |

At one million requests per second on one core, only calls and the
capability check fit on every request. A system call in a minimal kernel
needs about three requests per crossing, a round trip to a server in
another address space about nineteen to twenty-one, and a cross-core round trip about
nine (or an asynchronous design that does not wait for the reply).

## Limits

- **Not bare metal, in either direction.** The VM runs under WHPX, and
  Windows itself runs as the root partition of Hyper-V, because
  virtualization-based security is on. Every TLB miss in both therefore
  walks nested page tables, so the refill rows are upper bounds. The
  numbers are also lower bounds for a hardened kernel: the probe's entry
  path has no speculative-execution mitigations, and a kernel that
  isolates hostile applications on Zen 3 may need some at entry or on an
  address-space switch. Which ones, and their cost, is R25's question.
- **PCID was not measured.** WHPX does not give the guest PCID, and
  Windows does not let a user program load CR3. The PCID rows of the
  probe run only where the CPU reports PCID: on bare metal.
- **The second vCPU's placement is the host's.** The VM's cross-core rows
  do not say which host cores ran the two vCPUs, so they check the
  mechanism only. The native rows pin each thread to a logical processor
  and are the cross-core result.
- **TSC steps.** Single operations are resolved to 10 ns. The medians in
  the table come from block rows; the single rows' percentiles are
  multiples of 10 ns.
- **Turbo and load.** The core clock is not fixed; the TSC runs at a
  constant 3.39 GHz while the cores boost, so nanoseconds are the
  comparable unit, not core cycles. Other lanes on the shared host were
  running during the runs (load 6–12 %); they show in the maxima.
- **Boot-to-boot state and code layout.** Rows that miss the TLB vary
  between boots of the same binary by up to 1.8 times, all at once
  (a slow boot), and code placement alone moved one call row by 0.23 ns
  ([across eleven boots](#across-eleven-boots)). One boot or one build
  of a row is therefore not its value: compare builds only in
  alternating boots, and report the address-space rows as a range over
  boots.
- **The paths are minimal.** The probe's system call has no argument
  copying, no scheduler and no capability space walk beyond one table.
  Its thread switch saves six registers, not a full context. Its
  capability table is flat; seL4 walks a tree of CNodes. The results bound
  the cost of the hardware crossing and of one check, not of a kernel's
  whole path.
- **The workload is a choice, not a measurement.** Whether the owner's
  selected applications (games, local inference, builds) cross often
  enough for these costs to matter has not been measured.

## Bare-metal boot (not done)

What would settle the TLB-refill and PCID rows: boot the same
`BOOTX64.EFI` from a USB stick on the workstation, with Secure Boot off,
and read `boundary-probe.txt` from the stick. The probe writes its own
report and needs no network or disk. It would need the owner's go and a
reboot of the shared host, so it is listed as a candidate, not run.
