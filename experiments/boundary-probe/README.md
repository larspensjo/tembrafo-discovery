# Boundary probe (R05, R06)

On the workstation's Ryzen 7 5800X3D, what does each of these cost? A call
into another component in the same address space, a system call round trip,
an address-space switch with and without PCID, and a message between two
cores through shared memory. Which of them can be crossed on every request,
and which only once per batch? And what does one capability lookup and
rights check add to the same system call? Since 2026-12-07 (R25): what do
the Zen 3 mitigations that a kernel must apply between hostile
applications add to a system call and to a round trip into another
address space? And, for the bare-metal run, with the TSA microcode
`0x0a201211` that the probe loads itself
([microcode loader](#microcode-loader-2026-12-07-r25))?

The [handoff](../../handoff.md#next-step) asked for this step because the
owner's
[decision on two application paths](../../decision-log.md#2026-12-03---two-application-paths-hardware-walls-first)
waits for it, and because the isolation research could only quote other
machines' baselines
([comparison](../../research/isolation/research.md#comparison-of-the-rust-systems)).
The verdict is in the
[isolation candidates](../../research/isolation/application.md#boundary-probe-r05-r06).

## What runs

- `probe.rs`, `probe_hw.rs` and its six `probe_hw_*.rs` children form a small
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
- `ucode.rs` is the microcode file parser and SHA-256, safe code shared by
  the probe, `ucode_tool.rs` (extracts and checks the file on Windows) and
  `ucode_test.rs` (its tests); see the
  [microcode loader](#microcode-loader-2026-12-07-r25).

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
| Mitigation parts (R25) | Ring 0, blocks of 16, each operation one call to an assembly function: a bare `ret`; the system-call body returning with `ret` or through the safe-RET thunk; the SRSO untraining sequence; `verw` on the kernel data selector; the 32-call return fill; IBPB (`wrmsr` of bit 0 to `PRED_CMD`); IBPB with the fill; SBPB (bit 7); a `SPEC_CTRL` write alternating STIBP and SSBD on and off (no call; run only if the probe's check of exactly that value passed); and CPUID leaf 0, which is always a VM exit in a guest. |
| Mitigated system call | Ring 3, blocks of 64, each variant alternating with the same path unmitigated (call 4). Call 5 adds VERW before `sysretq`; call 6 the safe-RET policy (untraining on entry, the kernel body returning through the thunk); call 7 IBPB with the fill on entry; call 8 is policy A, safe RET with VERW; call 9 policy B, IBPB on entry with VERW. Calls 4 to 14 are reached through a tree of four bit tests on the call number, so every variant takes the same four direct branches and no indirect one; their body is `a0 ^ a1` in assembly, as call 0's in Rust. |
| Mitigated switch | Ring 3, the thread-switch round trip into the other space, blocks of 64, alternating with the unmitigated variant (call 10). Call 11: policy A plus IBPB with the fill before each CR3 load, the IBPB helper returning through the safe-RET thunk as Linux's `RET` does; call 12: policy B with the entry IBPB alone; call 13: policy B plus IBPB at the switch, as Linux does when its user-space IBPB is on; call 14: IBPB at the switch alone. Each switch returns its own call number, which thread B passes back. |

The mitigation sequences copy Linux v7.3 (`c03c1a14`) as it runs on
family 19h. On entry, Linux's safe-RET mode calls
`srso_alias_untrain_ret` and makes every kernel function return jump to
`srso_alias_return_thunk`; on Zen 3 it selects these *alias* variants
(`arch/x86/kernel/cpu/bugs.c`, `srso_apply_mitigation`), whose untraining
sequence sits at a 2 MiB boundary and whose safe return at the same
address with bits 2, 8, 14 and 20 set, so that the two alias in the
branch target buffer (`arch/x86/lib/retpoline.S`,
`arch/x86/kernel/vmlinux.lds.S`). The firmware loads the probe at an
address it does not control, so the probe writes the three sequences into
a 4 MiB buffer at run time and patches its call sites to reach them with
direct `call` and `jmp`, as Linux's alternatives do. IBPB is Linux's
`write_ibpb` (`arch/x86/entry/entry.S`): the `PRED_CMD` write, then the
32-call fill that Zen 3 needs because its IBPB leaves return predictions.
Linux ends `write_ibpb` with `RET`, which under safe RET is a jump to
the return thunk (`arch/x86/include/asm/linkage.h`), so policy A's switch
uses a copy of it that returns through the thunk. In IBPB-on-entry mode
Linux drops the untraining and the thunk. VERW is Linux's
`CLEAR_CPU_BUFFERS`, the last instruction before `sysretq`
(`arch/x86/entry/entry_64.S`). The probe's mitigated paths have no
indirect branch, dispatch included, so retpolines would change nothing in
them. The switch path's only function call is the IBPB helper, so there
safe RET costs the untraining and one thunked return per switch.

Before any timing, the probe reads the microcode patch level (MSR
`0x8B`), reads `DE_CFG` (MSR `0xC0011029`), sets its bit 1 as Linux's
`init_amd` does to make LFENCE dispatch serializing and reads it back,
reads `SPEC_CTRL`, writes it with STIBP and SSBD set, reads it back and
restores it, and tries IBPB and SBPB writes to `PRED_CMD`; a write that
raises #GP is reported as refused and its rows are skipped. Linux takes
an accepted SBPB write on bare-metal family 19h as the sign of the
IBPB-extending microcode (`arch/x86/kernel/cpu/amd.c`). `release` puts
`DE_CFG` back and reads it back; a refused write or a mismatch fails the
handover, as below.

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
  succeeded, `DE_CFG` included; otherwise it prints `== incomplete ==` and exits with 0x11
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

From this directory in PowerShell. `build.ps1` prints the host's free
memory before every `rustc` call; until 2026-12-07 it refused to build
below 5,000 MB, and since then, at the owner's word, it builds anyway and
the figure is recorded. `run-vm.ps1`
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
the SHA-256 of its `.text` section. That hash covers machine code only:
the loader's approved patch digest and the report strings lie in
`.rdata`. So the file that goes onto boot media is also recorded by the
SHA-256 of the whole file, which identifies those exact bytes but not a
rebuild (two rebuilds of the same source on 2026-12-08 gave file hashes
`56ba3468…` and `789d6c71…`). Comparing rebuilds across a data change
would need `.rdata` hashed beside `.text` (review of 2026-12-08,
finding 12). `llvm-objcopy` comes with the rustup
component `llvm-tools`:

```powershell
llvm-objcopy --dump-section .text=build\text.bin build\esp\EFI\BOOT\BOOTX64.EFI build\discard.efi
(Get-FileHash build\text.bin).Hash
```

| Source | Build | `.text` SHA-256 |
| --- | --- | --- |
| Commit `c8665a3`, probe before the split of `probe_hw.rs` ("old") | `BOOTX64.EFI` | `f81512d0e68a99c3d9b97010d290b86a1e5f448624ab0dfa69a00ddeaab5f18e` |
| Commit `a6090ba`, after the split ("new") | `BOOTX64.EFI` | `01eaaf60ad49bb064baf1cbdacf80beeb56c6e68c94e640e9e7ba62fdef62153` |
| Commit `95ef8fb`, with the review fixes | `BOOTX64.EFI` | `c721282b9018d55f7d5cdedb05b08c3e8070c7d180123c29150cc62a7f991296` |
| Commit `95ef8fb` and this revision (`native.rs` and `common.rs` unchanged) | `native.exe` | `0792fa170dc3d6171d352a448413ad42e9c830f0295248498272688b1f85d176` |
| First mitigation build (R25), superseded: indirect dispatch, policy A's IBPB helper not thunked | `BOOTX64.EFI` | `edee75f715a5925fc68719c25bd8b44a6db191f7ed080e3de6d24532a2f66a88` |
| Commit `82fcdf8`, mitigation rows with the review fixes | `BOOTX64.EFI` | `424e8205d9a4ec3cccb87b57cf6cd9d2852f64da38163fb8d22bd726614092b6` |
| Microcode loader before its review, superseded | `BOOTX64.EFI` | `e7cd7f21c98053a3c9d2ab8a2751109df75342b200a377cbf1894145f36b3697` |
| The microcode loader with the review fixes of 2026-12-07; ran on bare metal that evening ([below](#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)). File SHA-256 of the copy on the stick: `440387e78c1bec1fc22d066064c594af9c79795ec686345545a1812c25858bc8` | `BOOTX64.EFI` | `c262e752b9d7faf5a0eaabbeee8b816b8566cae32b7a379a19c87d70b7da43eb` |
| First build with the fixes of the review of 2026-12-08, superseded (a misleading skip reason, [below](#review-of-2026-12-08)) | `BOOTX64.EFI` | `f0d27271b790e766b0c9b9267b2dd148e27828e7196b73a5150afff648a39b82` |
| This revision, with the fixes of the review of 2026-12-08; guest-tested only ([below](#review-of-2026-12-08)) | `BOOTX64.EFI` | `a062c0fb02eb78c53e931dc77624ce51d80e2025ef8fb05b468885171350ee49` |
| Planted test build, not kept: the loader's not-newer check bypassed ([below](#microcode-loader-2026-12-07-r25)) | `BOOTX64.EFI` | `e3b61e79be670b938c7864bb62b013b5dcc6227f5d411069af4ce84bc9e949c9` |
| Planted test builds after the review, not kept: A, B1, B2, C, D ([below](#microcode-loader-2026-12-07-r25)) | `BOOTX64.EFI` | A `b1b91010c19a1bd341018404228b90aa24e03efde0ab877d471793a891c9bac2`, B1 `cfc3fd5f1fd74e054d56cfd3192bee92010aba7ef7d69e1cb25cf42a79975c70`, B2 `e6a87e6c24f77f339e8d319dae76518dca10951dc7c28b4c31d5b012e5560ea2`, C `73d326acc4018af8adc1fe8bc6d2f9c014543aa6cfacbaf58437456205b0fdd3`, D `c76b4c7bb5ddacd75d0b5ba72bc54ee356d823ce02bc58eda34a26914ef125cb` |
| Planted test builds for the review of 2026-12-08, not kept: P1–P4 on `f0d27271…`, P3 again on `a062c0fb…` ([below](#review-of-2026-12-08)) | `BOOTX64.EFI` | P1 `d71854b48e0e12367b48bb13f13aa3e721cf31f9294edfc5ddfdc6378fa2aa45`, P2 `57a51600f1ce100e437623b96f20e5126043efc9acbb4e0bff1862464bdb4f86`, P3 `97af4f4df9d0ad851883a42ab9c346020498ecac539d530dc52caec302ff698e`, P4 `0eb7961b0afb9845bd58860554d7f958974f090c89f9b2ffca6f77dc985fd733`, P3 again `d407ae803327436ef65a1bd659c0f3873547bcc03e00d95fc992b16f6cdbc6ae` |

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
  memory. The [mitigation rows](#mitigation-rows-in-the-guest-2026-12-07-r25)
  give what R25's mitigations add, in the guest; the
  [bare-metal run](#bare-metal-run-on-2026-12-07) gives one boot without
  virtualization and without them.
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

## Mitigation rows in the guest, 2026-12-07 (R25)

The question from the [R25 verdict](../../research/security/application.md#mitigation-measurement):
what do the Zen 3 mitigations that a kernel must apply between hostile
applications add to a system call and to a round trip into another
address space? Which crossings still fit on every request, and how large
must a batch be for the rest? Two policies are timed, both after Linux
v7.3 on family 19h: **A**, safe RET (untraining on every entry, and the
safe-RET thunk for every kernel function return); and **B**, IBPB with
the return fill on every entry. Both add VERW before every return to
user mode. At a switch between address spaces, A adds IBPB with the
fill; for B the measurement plan also asks for that switch IBPB (call
13), and call 12 times B with the entry IBPB alone. The rows are
described under [what runs](#what-runs).

Six boots of the build `424e8205…` (below) ran between 15:12:07 and
15:12:40, with the orchestration session's go. Free memory was
9,074–9,245 MB and the host's processor load 2–9 % before each boot; no
`cargo` or `rustc` ran before or after any of them. The reports are in
[`results/`](results/) (`2026-12-07-r4-vm-*`). Boots 1 and 2 ran the
other-space switch block at 190 ns instead of 176–177 ns, the slow
state described [above](#across-boots-and-builds); all six are kept.

**Superseded first batch.** Six boots of an earlier build, `edee75f7…`,
ran at 14:25:26–14:26:57 (`2026-12-07-r3-vm-*`, kept unchanged). A review
the same day found two faults in it, both fixed in `424e8205…`: calls 4
to 14 were reached through an indirect jump, which a hostile-domain
kernel would have to protect with a retpoline, so the complete crossings
left out that cost; and policy A's switch called `write_ibpb`, whose
plain `ret` bypassed the thunk that Linux's `RET` jumps to. The fixed
build reaches every variant through the same four direct branches, and
policy A's IBPB helper returns through the thunk. The same review made
the `SPEC_CTRL` check write the exact value the timed loop writes and
made a failed `DE_CFG` restore fail the handover. The typical paired
differences changed little: policy A's system call adds +23 to +24 ns in
the typical boots of both batches, and the round trips moved by up to
15 ns, except policy A's in boot 6 (+497 ns against +455 to +460). VERW
now adds +1.4 to +1.6 ns at the median instead of 0 to +0.6 ns.

**What the guest reports.** The microcode patch level reads
`0xffffffff`: Hyper-V hides it. *Inference:* the guest runs on the
host's microcode, which Windows reported as `0x0a201205` on 2026-12-07
([lab inventory](../../environment.md#cpu-security-features-observed-2026-12-07)),
below the TSA revision, so VERW here does not clear the TSA buffers.
`DE_CFG` reads 0, and setting bit 1 is accepted but reads back 0, so the
guest cannot make LFENCE serializing; it gets what the host set; the
restore wrote 0 and read 0 back. `SPEC_CTRL` reads 0, accepts STIBP and
SSBD (reads back `0x6`) and is restored to 0. IBPB is accepted; SBPB
raises #GP. CPUID Fn8000_0008 EBX is `0x1102d005` (under Windows
`0x3112d215`) and Fn8000_0021 EAX is 0.

**Who executes the MSR writes is open.** A CPUID, which is always a VM
exit and here is handled by QEMU in user space, takes 3,854–3,866 ns.
IBPB takes about 182 ns over a bare call and a `SPEC_CTRL` write 51 ns.
*Inference:* neither goes out to QEMU. Hyper-V could still handle them
itself, at a cost these rows cannot tell apart from the hardware's. The
182 ns fits the published 738–808 cycles per IBPB on other Zen 3 chips
at this CPU's 4.5 GHz boost (164–180 ns). The bare-metal run will give
the native cost under the microcode it records, and so the size of any
guest/native difference; similar figures would fit either path, and a
difference could also come from a change of microcode. Attributing the
guest figures to interception needs independent evidence of the
guest's execution path, such as a hypervisor exit trace.

Parts, ring 0, six boots (median; mean). The bare call is included in
each row; the third column subtracts it.

| Part | Per operation | Over the bare call |
| --- | --- | --- |
| Bare call and `ret` | 1.87 ns; 1.82–1.92 | — |
| Body returning with `ret` | 1.87 ns; 1.83–1.91 | 0 |
| Body returning through the safe-RET thunk | 6.26 ns; 6.18–6.32 | +4.4 ns per kernel return |
| SRSO untraining sequence (alias) | 18.8–22.5 ns; 20.0–21.9 | +17 to +21 ns per entry |
| VERW (TSA microcode not loaded) | 2.50–3.75 ns; 2.72–3.77 | +0.6 to +1.9 ns |
| Return fill, 32 calls | 27.5 ns; 27.8–27.9 | +25.7 ns |
| IBPB | 180.3–184.7 ns; 183.3–193.8 | +178 to +183 ns |
| IBPB and the fill (`write_ibpb`) | 203.5–216.0 ns; 203.1–220.7 | +202 to +214 ns |
| `SPEC_CTRL` write, STIBP and SSBD toggled (no call) | 50.7 ns; 50.8–51.6 | — |
| CPUID leaf 0, a VM exit to QEMU | 3,854–3,866 ns; 4,150–4,686 | — |

Complete crossings, ring 3, blocks of 64. Each variant alternates with
the unmitigated assembly path (call 4 or call 10) within one run, and
"before" is that adjacent control, so the change is attributed to the
mitigations alone. "Added" is the paired difference; the variant was
slower in 99.8–100 % of pairs, except VERW alone.

| Crossing | Added (median; mean) | Before (mean of the control) | After (median; mean) |
| --- | --- | --- | --- |
| System call + VERW on exit | +1.40 to +1.56 ns; +0.08 to +1.63 (slower in 61–100 % of pairs) | 20.4–24.8 ns | 21.9–22.1 ns; 22.1–24.9 |
| System call + safe RET (one kernel return) | +23.3 to +26.9 ns; +22.4 to +26.9 | 20.4–30.8 ns | 43.8–57.3 ns; 42.9–57.6 |
| System call + IBPB and fill on entry | +202 to +223 ns; +211 to +234 | 21.1–28.9 ns | 223–253 ns; 232–262 |
| **System call, policy A**: safe RET + VERW | +23.2 to +28.0 ns; +21.7 to +28.4 | 20.7–30.7 ns | **43.0–58.4 ns; 42.4–59.1** |
| **System call, policy B**: IBPB on entry + VERW | +203 to +228 ns; +209 to +242 | 21.2–28.3 ns | **223–257 ns; 230–270** |
| Round trip + IBPB and fill at each switch only | +403 to +431 ns; +420 to +450 | 188–209 ns | 586–649 ns; 619–660 |
| **Round trip, policy A** + IBPB at each switch | +451 to +497 ns; +470 to +508 | 186–207 ns | **629–714 ns; 666–709** |
| **Round trip, policy B as planned**: IBPB on entry and at each switch | +817 to +819 ns; +841 to +892 | 181–210 ns | **995–1,009 ns; 1,022–1,102** |
| Round trip, policy B reusing the entry IBPB (no switch IBPB) | +411 to +445 ns; +426 to +465 | 185–205 ns | 589–662 ns; 616–670 |

In boot 5 both arms of the policy-A and safe-RET system-call pairs ran
about 10 ns slower (control 29–31 ns), and the paired difference was
+27 to +28 ns instead of +23 to +24; the upper ends of those rows come
from that boot.

Derived from the tables:

- **Safe RET is the cheap policy for system calls; IBPB is the cost of
  switching.** Policy A roughly doubles the minimal system call (21 →
  42–48 ns, 59 in boot 5); policy B makes it about eleven times dearer
  (230–270 ns), because every entry pays an IBPB. Per entry, the
  untraining costs 17–21 ns, and each kernel function return through the
  thunk 4.4 ns. The probe's system call makes one kernel return; a real
  kernel path makes many, so policy A's system call grows by about 4.4 ns
  per return (*inference*, from the parts).
- **A round trip into another address space costs about 3.5 times as
  much with policy A** (186–207 → 666–709 ns mean) **and about 5.4 times
  with policy B as planned** (181–210 → 1,022–1,102 ns), which pays four
  IBPBs per round trip against A's two. With IBPB the barrier dominates
  both.
- **Reusing B's entry IBPB at the switch is a candidate optimization,
  not an established equivalent.** Without the switch IBPB, B's round
  trip costs 616–670 ns, close to A. In the probe's path no user code
  runs between the entry IBPB and the CR3 load, but this run measures
  only cost; that it protects as well as Linux's separate switch IBPB is
  a separate claim that needs evidence.
- **VERW costs 1–2 ns here, without its effect.** The measured VERW does
  not clear the TSA buffers on this microcode (*inference*, above). What
  it costs with `0x0a201211` is unmeasured.
- **The parts add up.** Policy A's system call (+23–24 ns in the normal
  boots) matches the untraining plus one thunk return; the IBPB system
  call (+202–223 ns) matches `write_ibpb` (+202–214 ns) plus the probe's
  own branches predicted afresh after the IBPB (*inference*).

**Against the yardstick** (1 % of a 1 µs request, the
[threshold above](#the-verdicts-threshold-and-workload)), from the means
of the six boots, before against the adjacent unmitigated control. The
smallest batch is the number of requests over which one crossing must be
spread to stay at 10 ns per request.

| Crossing (guest) | Before → after (mean) | Share of 1 µs after | Break-even rate per core after | Smallest batch at 10⁶/s, before → after |
| --- | --- | --- | --- | --- |
| System call, policy A | 20.7–30.7 → 42.4–59.1 ns | 4.2–5.9 % | 169,000–236,000/s | 3 → 5 (boot 5: 4 → 6) |
| System call, policy B | 21.2–28.3 → 230–270 ns | 23–27 % | 37,000–43,000/s | 3 → 24–28 |
| Round trip, policy A | 186–207 → 666–709 ns | 67–71 % | 14,100–15,000/s | 19–21 → 67–71 |
| Round trip, policy B as planned | 181–210 → 1,022–1,102 ns | 102–110 % | 9,100–9,800/s | 19–22 → 103–111 |
| Round trip, policy B reusing the entry IBPB (candidate) | 185–205 → 616–670 ns | 62–67 % | 14,900–16,200/s | 19–21 → 62–67 |

The Rust-dispatcher system call (`syscall block without check`, a
different implementation of the same call) took 19.3–19.6 ns, a batch of
two; the assembly control costs 1–3 ns more at the median, which its
tree of four branches fits (*inference*).

No mitigated crossing fits on every request at a million requests per
second. With policy A a system call needs a batch of five requests, and
a round trip to a service in another address space about seventy;
policy B as planned needs about a hundred and ten per round trip.

**Effect on the old rows.** The system-call block without the check took
19.3 ns (mean 19.3–19.6) against 20.66 ns before the mitigation rows
were added, with the cap-check difference at +0.62 ns median as before.
*Inference:* code placement, as [before](#across-boots-and-builds). The
other-space switch block took 175.8–190.0 ns, within the earlier range.

**Limits of these rows.**

- Guest only. Who executes the MSR writes is open (above), and the round
  trip carries the guest's nested-paging refill, which bare metal did
  not have ([bare-metal run](#bare-metal-run-on-2026-12-07)).
- VERW ran without the TSA microcode (the guest cannot load it; the
  [loader](#microcode-loader-2026-12-07-r25) is for the bare-metal run,
  [measured later](#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)),
  and whether this microcode's IBPB
  also flushes return-address predictions against Inception is unknown,
  so the IBPB cost may differ under newer microcode.
- The probe's paths are minimal: one kernel function return per system
  call and one (the IBPB helper's) per switch, no indirect branches, so
  no retpolines. A real kernel's safe-RET cost scales with its returns,
  and every branch predicted afresh after an IBPB costs more on a longer
  path.
- STIBP and SSBD were timed only as a `SPEC_CTRL` write; no row runs with
  them set, and the SMT cases (SQUIP) are handled by not sharing a core.
- The rows assume hostile domains may follow each other on a core without
  a cache flush, as the R25 verdict does until the owner answers the
  [threat-model question](../../research/security/application.md#threat-model-question-for-the-synthesis).

## Microcode loader, 2026-12-07 (R25)

For the bare-metal run the owner chose on 2026-12-07 that the probe loads
the TSA microcode `0x0a201211` itself, for that boot only, under three
conditions the orchestration session set: the file comes from the Ubuntu
image already on the stick, with its SHA-256 here; the probe loads it on
every core it uses, reads the revision back on each and refuses to
measure if the cores differ or the load did not take, reporting the
revision before and after on each core; and these notes say what the
guest can and cannot test
([answer](../../research/security/application.md#open-owner-questions)).

**The file.** On the stick's `LINUXLIVE` partition, `casper/initrd` of
Ubuntu 26.04.1 LTS (release 20260826) has the MD5 that the image's own
`md5sum.txt` lists (`021abbb0b79808e03559dd10d0f19771`). Its first,
uncompressed cpio archive holds `kernel/x86/microcode/AuthenticAMD.bin`,
the file Linux loads early, a concatenation of AMD's per-family
containers; the image's manifest lists `amd64-microcode
3.20251202.1ubuntu2` and `linux-firmware 20260319`. So the probe reads
this concatenated file, not linux-firmware's
`amd-ucode/microcode_amd_fam19h.bin` itself; the patch is identified by
its digest either way. No download was needed.

| Item | Value |
| --- | --- |
| `AuthenticAMD.bin` | 304,866 bytes, SHA-256 `c18249c6140b175d6247ecfd1849be550cfd4755729c2287191138876f73c533` |
| Patch for CPUID `0x00A20F12` | ID `0x0a201211`, in the container at offset 46,666, patch at offset 113,982, 5,568 bytes, `data_code` `09132024`, `processor_rev_id` `0xa212` |
| Patch SHA-256 | `69a117ecd0f66c95e21ec5591a520a27c4edd5591fbf00ff0888b5e112b6cc27`, equal to the entry for `0xa201211` in Linux v7.3 `arch/x86/kernel/cpu/microcode/amd_shas.c` |

Linux v7.3 requires that digest check on this CPU: its cut-off for
`0xa2012` revisions is `0xa201212`, and the firmware's `0x0a201205` lies
below it (`amd.c`, `get_cutoff_revision`, `need_sha_check`). Linux 7.0
booted from the same stick on 2026-12-07 loaded this patch from this
initrd: "Updated early from: 0x0a201205", and `/proc/cpuinfo` shows
`0xa201211` on all sixteen logical processors
([Linux check](results/2026-12-07-linux-check/dmesg-selected.txt)).

**What the probe does.** It finds the second processors it measures once
per boot, through the firmware's MP services: the boot processor's SMT
sibling and one other core. Both phases and the load use these same
processors. If the firmware cannot be asked (no MP services, or a
`WhoAmI`, `GetNumberOfProcessors` or `GetProcessorInfo` call fails), the
run is incomplete and nothing is loaded; a processor the firmware reports as absent or
disabled is not measured. Before any timing, while the firmware owns the
machine, it reads `\AuthenticAMD.bin` from its boot volume (at most
512 KiB; a file of exactly 524,288 bytes is accepted), reports the
file's SHA-256, and scans the containers as Linux v7.3 does on family
17h and later (`scan_containers`, `verify_patch`, `mc_patch_matches`): a
patch matches when the CPUID its ID encodes equals the CPU's, the last
match in the first container holding one wins, and a malformed or
chipset-specific section ends its container. Unlike Linux, `ucode.rs`
bounds-checks every length and accepts a patch only if its SHA-256 is
listed for its ID (one entry, copied from `amd_shas.c`). It also omits
one filter: Linux's `verify_patch` skips a patch that lies on the other
side of the signing cutoff from the running revision
(`get_cutoff_revision`, `0x0a201212` for this CPU), before matching. With
the firmware's `0x0a201205` below the cutoff, Linux considers only
patches at or below it, which `0x0a201211` is. A file holding matching
patches on both sides of the cutoff could therefore give Linux a usable
patch and the probe a refusal, if the last match lies above it. The
probe accepts one known patch and refuses everything else, so the
difference can only turn a load into a refusal. Only an `EFI_NOT_FOUND`
from opening the file counts as no file; any other failure to open or
read it makes the run incomplete. Then:

1. *Levels before phase 1,* only if a patch passed: the patch level (MSR
   `0x8B`) of every measured processor, read only. If one could not be
   read, or they differ, nothing is loaded and phase 1 runs alone.
2. *Phase 1:* every row, on the firmware's microcode.
3. *Load,* only if phase 1 completed: the probe takes the boot processor
   again, reads the level, and only if it is lower than the patch ID
   writes the patch's address, copied to two page-aligned pages, to
   `PATCH_LOADER` (MSR `0xC0010020`) through the same #GP-safe write as
   the mitigation MSRs, reads the level back and releases the CPU.
   Linux's `__apply_microcode_amd` does the same, without a flush on
   family 19h. Only if that write took and the CPU went back to the
   firmware as it was does the probe run, on each measured second
   processor through the firmware's MP services, a read of the level,
   the write if the level is lower than *or equal to* the patch ID, and a
   read back. Linux v7.3 writes at an equal level too
   (`load_ucode_amd_bsp`, `apply_microcode_amd`: "Allow application of
   the same revision to pick up SMT-specific changes even if the revision
   of the other SMT thread is already up-to-date").
4. *Phase 2:* every row again, only if `ucode::decide` allows it: every
   measured processor read one level before phase 1, below the patch
   ID; the boot processor's level was still below it just before the
   write; and every processor accepted the write and reads back the
   patch ID. If phase 2 cannot run and no processor's level changed (a
   write the CPU declines, or one it accepts while the level reads back
   unchanged), the result is `REFUSED`, and the report ends `== done:
   phase 1 only; phase 2 refused ==`. If a processor's level changed, or
   a write was accepted and the level after it could not be read, the
   result is `PARTIAL`: the report lists each such processor and ends
   `== incomplete: partial microcode update, phase 2 not run …==`,
   because the processors may disagree until the next reset (review of
   2026-12-08, finding 1). A file that is absent (`EFI_NOT_FOUND`),
   oversized, unmatched or mismatching gives phase 1 only, with the
   reason. An execution error (a firmware call that failed, including
   opening or reading the file and counting the processors; a processor
   the firmware did not run the probe's code on; a failed take; or a
   handover that did not restore the firmware's state, `SPEC_CTRL`
   included, after phase 1 or after the load) gives `no load` or
   `FAILED`, and the run ends `== incomplete ==` (`EFI_ABORTED`, QEMU
   exit 35). The level lasts until the next reset.

Every MSR access outside the probe's own takeover, on the firmware-owned
boot processor and on the second processors, runs with interrupts off
under a copy of that processor's interrupt table whose #GP vector enters
the probe's recovery handler through the current code segment
(`with_gp_recovery` in `probe_hw_microcode.rs`); the table and the
interrupt flag are put back afterwards. A refused access is reported as
`write refused (#GP)` or an unread level, not left to the firmware's
handler. The report gives, for each processor, the level before phase 1,
the level just before the write, what was written, and the level after.

Where the firmware has no task register, the probe's TSS selector stays
in TR after a release. A later `take` therefore decides whose selector
TR holds with `handover::task_register` (`handover.rs`, tested in
`handover_test.rs`): the selector the last release left behind means the
firmware still has none; any other selector is the firmware's own and is
restored at the release; and the probe's old selector over a busy TSS in
the firmware's current GDT is ambiguous, so the take is declined. Until
the review of 2026-12-08 a later take always reused the first take's
value (finding 5). Firmware descriptor tables are read and written
without assuming alignment (finding 6).

**Commands.**

```powershell
.\build.ps1 -Only ucode    # parser and handover tests, then build\ucode_tool.exe
.\build\ucode_tool.exe extract E:\casper\initrd build\esp\AuthenticAMD.bin
.\build\ucode_tool.exe check build\esp\AuthenticAMD.bin 00A20F12 0a201205
```

For the bare-metal run, `AuthenticAMD.bin` goes to the root of `PROBE`,
beside `EFI\BOOT\BOOTX64.EFI`.

**Tests of the parser.** `ucode_test.rs` checks SHA-256 against FIPS
180-4 vectors and lengths around the padding boundary, the patch-ID
encoding, and synthetic files for every refusal: no or truncated
container, truncated equivalence table, a patch for another stepping or
family, truncated, short and chipset-specific sections, last match wins,
an unknown or mismatching digest and an oversized patch, plus the cpio
walk. These eight tests passed before the review; ten more came with it
(below). Ten builds that each undo one rule (family
check, CPUID match, chipset refusal, digest check, unknown-digest
refusal, size limit, last match wins, short-section check, SHA-256
padding, cpio padding) each fail at least one test. `ucode_tool check`
on the real file reports the patch, offsets and digest of the table
above and refuses `0x00A20F10`'s patch (`0x0a20102e`) for want of a
known digest.

**First guest boots,** superseded by the review fixes below
(2026-12-07, 17:21–17:23, build `e7cd7f21…` unless noted, the usual
VM, 10.75–10.83 GB free, no compiler running; all four
exited with code 33; [log](results/2026-12-07-ucode-vm-log.txt)):

| Boot | File | What the loader printed | Refused at |
| --- | --- | --- | --- |
| [1](results/2026-12-07-ucode-vm-1-real.txt) | The real file | digest matches; after phase 1: "boot processor before 0xffffffff, not written (level not lower than the patch), after 0xffffffff", the other vCPU read only, then `REFUSED` | The not-newer check: Hyper-V reports the level as `0xffffffff`, as in every guest run |
| [2](results/2026-12-07-ucode-vm-2-corrupt.txt) | One bit of the patch flipped (file `235a7432…`) | "patch 0x0a201211 does not match its known SHA-256 digest; no load, phase 1 only" | The digest check, before phase 1 |
| [3](results/2026-12-07-ucode-vm-3-none.txt) | None | "no microcode file on the boot volume; no load, phase 1 only" | Reading the file |
| [4](results/2026-12-07-ucode-vm-4-planted.txt) | The real file, planted build `e3b61e79…` | "boot processor before 0xffffffff, written, after 0xffffffff", the other vCPU read only, then `REFUSED` | The read-back: Hyper-V accepted the `PATCH_LOADER` write without a fault and changed nothing |

Boot 4 ran a build with the not-newer check bypassed, the orchestration
session's test design. The plant was marked in the tree while it
existed, went only to the VM's drive, and was then reverted in place;
the sources' hashes matched those taken before the plant, and the
rebuild's `.text` hash was `e7cd7f21…` again.

**Review of 2026-12-07.** The owner's review of the staged loader raised
seven findings; all held against the code and Linux v7.3, and all were
fixed. Where safe code can express a fix, it moved into `ucode.rs`
(`read_all`, `boot_writes`, `second_writes`, `uniform`, `decide`) with a
native test, and a scratch build that undoes only that fix fails the
test (seven such builds, m1–m7; each fails the test named for it below,
and m5 also fails `phase2_refused_without_a_real_increase_on_the_boot_processor`).
Where only the probe can show a fix, a planted build ran once in the
guest and was caught on the line and exit code written down before the
boot.

| Finding | Fix | Shown by | Only bare metal can confirm |
| --- | --- | --- | --- |
| P1: an SMT sibling that already reads the new level was not written | A second processor is written at a lower or equal level; the boot processor still needs a lower one; phase 2 needs every processor written | Tests `write_rules_follow_linux` (m1), `phase2_refused_for_a_sibling_that_only_reads_back_the_level` (m5) | Whether the sibling reads back the new level before its own write, and that the write at an equal level is accepted: the guest's two vCPUs are separate cores |
| P1: the processor set was found anew for the load and for each phase | Found once in `efi_main`; a failed firmware call is an error, not an absent sibling; phase 2 needs an entry for every processor | Planted D (boot 10): `WhoAmI` treated as failed; "second processors could not be listed: WhoAmI failed", "no load: the second processors could not be listed", no level or load section, no second-processor line, exit 35. `ap_targets` has one caller, and every other guest report names the same `cpu 1 (other core)` in the level read, both phases' cross-core rows and the load | — |
| P1: a #GP on a second processor reached the firmware's handler | `with_gp_recovery` on whichever processor makes the access | Planted A (boot 6): the second processor wrote SBPB to `PRED_CMD`, which the guest refuses; "write refused (#GP)", exit 33 | Recovery under the ASUS firmware's interrupt table |
| P2: the boot processor wrote before the others' levels were read | A read-only level on every processor before phase 1, kept apart from the levels around the write; no load unless they agree | Tests `uniform_needs_every_level_read_and_equal`, `phase2_refused_unless_phase1_levels_were_uniform_and_read` (m3), `phase2_refused_without_a_real_increase_on_the_boot_processor` (m6, m7); boots 1, 4, 6–9 print the levels | The real levels: `0x0a201205` expected on all three |
| P2: a failed handover did not stop the load | No load after an incomplete phase 1; no second processor written after a failed handover at the load | Planted B1 (boot 7): "no load: phase 1 did not complete", exit 35. Planted B2 (boot 8): "handover after the boot processor's load failed … no second processor written", exit 35 | — |
| P2: a failed dispatch counted as a refusal | `Decision::Failed`, a run marked incomplete | Test `an_execution_error_makes_the_run_incomplete` (m4); planted C (boot 9): "StartupThisAP for the microcode load failed", `FAILED`, exit 35 | — |
| P3: a file of exactly 512 KiB was refused | `read_all` asks for one more byte in a separate buffer | Tests `read_all_takes_a_file_exactly_as_long_as_the_buffer` (m2), `read_all_refuses_failed_and_overlong_reads`; boots 4 and 5 | — |

All eighteen tests pass. The rebuilt `ucode_tool check` selects the
patch of the table above from both padded files.

**Guest boots after the review** (2026-12-07, 18:13–18:18, build
`c262e752…` unless noted, the usual VM, 9.63–9.84 GB free, no compiler
running; boot 10 was added at the orchestration session's request to
close the one finding that had no test or plant; [log](results/2026-12-07-ucode2-vm-log.txt)). Each planted
build was marked in the tree, went only to the VM's drive, was booted
once and reverted; every source file then compared byte-equal with the
copy taken before the first plant, and the final rebuild's `.text` hash
was `c262e752…` again.

| Boot | File or build | What the loader printed | Exit |
| --- | --- | --- | --- |
| [1](results/2026-12-07-ucode2-vm-1-real.txt) | The real file | levels before phase 1 `0xffffffff` on both processors; boot processor "not written (level too high)"; the other processor not dispatched; `REFUSED` | 33 |
| [2](results/2026-12-07-ucode2-vm-2-corrupt.txt) | One bit of the patch flipped | "does not match its known SHA-256 digest; no load, phase 1 only" | 33 |
| [3](results/2026-12-07-ucode2-vm-3-none.txt) | None | "no microcode file on the boot volume; no load, phase 1 only" | 33 |
| [4](results/2026-12-07-ucode2-vm-4-exact-524288.txt) | The real file padded with zeros to 524,288 bytes | read whole, digest matches, then as boot 1 | 33 |
| [5](results/2026-12-07-ucode2-vm-5-over-524289.txt) | 524,289 bytes | "microcode file larger than the probe's 512 KiB buffer; no load, phase 1 only" | 33 |
| [6](results/2026-12-07-ucode2-vm-6-planted-A.txt) | Planted A, `b1b91010…`: second processors dispatched despite the refusal, writing SBPB | "cpu 1 (other core) before phase 1 0xffffffff, before write 0xffffffff, write refused (#GP), after 0xffffffff"; `REFUSED` | 33 |
| [7](results/2026-12-07-ucode2-vm-7-planted-B1.txt) | Planted B1, `cfc3fd5f…`: phase 1's handover reported failed | "no load: phase 1 did not complete"; no load section | 35 |
| [8](results/2026-12-07-ucode2-vm-8-planted-B2.txt) | Planted B2, `e6a87e6c…`: the handover after the load reported failed | "… no second processor written"; `FAILED` | 35 |
| [9](results/2026-12-07-ucode2-vm-9-planted-C.txt) | Planted C, `73d326ac…`: second processors dispatched to processor 999 | "StartupThisAP for the microcode load failed (EFI status 0x800000000000000e)"; `FAILED` | 35 |
| [10](results/2026-12-07-ucode2-vm-10-planted-D.txt) | Planted D, `c76b4c7b…`: the processor listing fails at `WhoAmI` | "second processors could not be listed: WhoAmI failed"; "no load: the second processors could not be listed"; no cross-core rows ("no second processor available") | 35 |

**What the guest showed** (*observed*, build `c262e752…`): the file is
read from the boot volume, whole up to exactly 512 KiB, and parsed in the
firmware's environment; a mismatching digest, a missing file and an
oversized file each refuse at their own check; every measured processor's
level is read before phase 1, on the firmware-owned boot processor and
through the MP services on the other; a level that is not lower prevents
the boot processor's write, and then no second processor is written; a
#GP on a second processor is recovered and reported; a failed handover
after phase 1 or after the load, and a failed dispatch, each end the run
as incomplete, as does a processor listing that fails; and two takes and releases in one boot hand the CPU back
complete with a firmware that has no task register, as the ASUS firmware
has none.

**What only bare metal can show:** a load that takes, the read-back after
it, the write of `PATCH_LOADER` on the second processors (in the guest
only the planted SBPB write ran there), the SMT sibling's level before
and after its own write, phase 2 and the third take it needs, and the
recovery under the ASUS firmware's interrupt table. The #GP branch of the boot processor's
`PATCH_LOADER` write did not run either, because Hyper-V did not fault;
the same recovery code runs in every boot for the refused SBPB write.
The bare-metal boot of the same evening showed the load taking on all
three processors, the sibling and phase 2
([results](#mitigation-rows-on-bare-metal-with-the-tsa-microcode-2026-12-07-r25)).

**Limits.**

- Only the processors the probe measures are read and loaded. The
  other thirteen logical processors stay in the firmware, and their
  levels during the run are unknown to the probe. Linux, booted from the
  stick, reported `0x0a201205` before its early load
  ([Linux check](results/2026-12-07-linux-check/dmesg-selected.txt)).
- Phase 2 runs after phase 1 in the same boot, so a difference between the
  phases mixes the microcode with the order of the runs and the
  boot-to-boot variation seen above.
- The digest table holds one patch. Another CPU, or a newer patch in a
  later image, is refused until its digest is added from Linux.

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
0x0a201205" to `0x0a201211`, the TSA revision. That build of the probe
loaded none, so its run had the older revision (the loader came that
evening). The TSC runs at 3.394 GHz, as in the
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
| 1 | `PROBE` | 1 GB | FAT32 | `EFI\BOOT\BOOTX64.EFI`, `.text` SHA-256 `c721282b…` (the review-fix build above) for the morning's boot, `c262e752…` and `\AuthenticAMD.bin` for the evening's (below); the report lands here |
| 2 | `LINUXLIVE` | 8 GB | FAT32 | The files of `ubuntu-26.04.1-desktop-amd64.iso` (Linux 7.0), checked against the ISO's `md5sum.txt` |
| 3 | `BACKUP` | 32 GB | NTFS | `linux-check\collect.sh` and its output folders; the owner's backups |
| 4 | — | 18 GB | ext4 | Created by the Ubuntu live system during its first boot on 2026-12-07 in the free space (the partition table showed `sda4` at 6.7 s, mounted read-write at 11.5 s); *inference:* Ubuntu's persistence partition |

For the second bare-metal boot, with the orchestration session's go and
after checking in the same command that `D:` carried the label `PROBE`
on the Verbatim disk, `PROBE` was changed in three ways: the morning's
report was renamed `boundary-probe-2026-12-07-run1.txt` (same SHA-256 as
[`baremetal-1`](results/2026-12-07-baremetal-1.txt)), `BOOTX64.EFI` was
replaced by the build `c262e752…`, and `\AuthenticAMD.bin`
(`c18249c6…`) was added. Nothing was deleted and no other partition was
written.

## Mitigation rows on bare metal, with the TSA microcode, 2026-12-07 (R25)

The owner booted the stick a second time on the evening of 2026-12-07,
with the build `c262e752…` and `\AuthenticAMD.bin` on `PROBE`, and the
probe ran to `== done ==`. Its report was written at 20:28:40 and is
[`results/2026-12-07-baremetal-2.txt`](results/2026-12-07-baremetal-2.txt),
copied unchanged (SHA-256 `b65816d9…`). One boot of one build. No
hypervisor (the CPUID hypervisor bit is clear), 16 logical processors,
the TSC at 3.394 GHz; Secure Boot was off (*inference:* the unsigned probe
ran). The boot followed steps 1–3 of the
[checklist](#the-boot-checklist-as-it-ran).

**The load took.** Phase 1 ran on the firmware's microcode; the probe then
loaded the patch and ran phase 2:

| Processor | Before phase 1 | Before its write | Write | After |
| --- | --- | --- | --- | --- |
| Boot processor | `0x0a201205` | `0x0a201205` | written | `0x0a201211` |
| cpu 1, the boot processor's SMT sibling | `0x0a201205` | `0x0a201211` | written | `0x0a201211` |
| cpu 2, another core | `0x0a201205` | `0x0a201205` | written | `0x0a201211` |

*Observed:* the SMT sibling already read the new level before its own
write, so the boot processor's load changed it too; the sibling's write
at the equal level, which Linux also makes, was accepted without a fault.
Phase 2's mitigation state reads `0x0a201211`. The level reads and loads
on the second processors ran under the #GP recovery on the ASUS firmware
and none faulted, so that recovery's fault branch is still exercised only
in the guest. The firmware again had no task register, and the CPU was
handed back after each phase. The other thirteen logical processors
received no load from the probe, which did not read them; their levels
during this run are unknown. The morning's Linux check, a separate boot,
read `0x0a201205` before Linux's own load, and this run shows that a
processor can read a new level before its own write (the SMT sibling
above), so that check does not settle them (review of 2026-12-08,
finding 9).

**What the microcode changed** (ring 0 parts, blocks of 16, the same boot;
median; mean):

| Part | `0x0a201205` (phase 1) | `0x0a201211` (phase 2) |
| --- | --- | --- |
| Bare call and `ret` | 1.87 ns; 1.87 | 1.87 ns; 1.87 |
| Body returning through the safe-RET thunk | 6.26 ns; 6.74 | 6.26 ns; 6.20 |
| SRSO untraining sequence (alias) | 18.15 ns; 18.41 | 18.15 ns; 18.41 |
| Return fill, 32 calls | 27.54 ns; 27.80 | 27.54 ns; 27.80 |
| **VERW** | **2.50 ns; 2.72** | **144.62 ns; 146.00** |
| IBPB | 172.79 ns; 173.64 | 181.56 ns; 183.02 |
| IBPB and the fill (`write_ibpb`) | 192.20 ns; 193.41 | 215.99 ns; 217.23 |
| **SBPB** | **refused (#GP)** | **174.05 ns; 174.57** |
| `SPEC_CTRL` write, STIBP and SSBD (no call) | 34.43 ns; 34.54 | 34.43 ns; 35.19 |
| CPUID leaf 0 | 30.67 ns; 31.51 | 30.67 ns; 30.98 |

- **VERW rose by about 142 ns per instruction.** The two timed rows,
  each including the bare call (1.87 ns), went from 2.50 to 144.62 ns
  (median), a ratio of about 58 between the rows; less the bare call,
  the instruction went from about 0.63 to about 142.75 ns. *Inference:* the TSA microcode makes VERW clear the
  buffers the TSA mitigation relies on ([SB-7029](../../research/security/research.md#speculative-and-shared-core-leaks-on-zen-3-r25)),
  and Linux 7.0 on this machine with the same revision reports
  "tsa: Mitigation: Clear CPU buffers"
  ([Linux check](results/2026-12-07-linux-check/vulnerabilities.txt)).
  The run times the instruction, not its effect. R25 found no published
  VERW cost on Zen 3.
- **SBPB is accepted only with the new microcode.** By the test Linux
  v7.3 applies on bare-metal family 19h (an SBPB write to `PRED_CMD`
  that does not fault, `arch/x86/kernel/cpu/amd.c`), `0x0a201211` carries
  the IBPB extension against Inception and `0x0a201205` does not. IBPB
  alone rose by 8.8 ns at the median.
- CPUID Fn8000_0021 EAX reads `0x0000004d` in both phases and Fn8000_0008
  EBX `0x111ef657`: loading the patch changed neither.
- Parts the microcode did not touch moved by 0.6 ns or less.

**Guest against bare metal, same microcode.** In phase 1, on the
host's revision `0x0a201205`, IBPB took 172.8 ns against 180.3–184.7 ns
in the [guest](#mitigation-rows-in-the-guest-2026-12-07-r25), and a
`SPEC_CTRL` write 34.4 ns against 50.7 ns; a CPUID took 30.7 ns against
3,854–3,866 ns. The guest paid 8–12 ns more per IBPB and 16 ns more per
`SPEC_CTRL` write; whether Hyper-V executes the writes or adds cost
around them these rows cannot tell. The native IBPB lies within the
published 738–808 cycles at this CPU's 4.5 GHz boost (164–180 ns); the
core clock during the run was not recorded.

Complete crossings, ring 3, blocks of 64, each variant alternating with
the unmitigated path (call 4 or call 10) in the same run. "Control" is
the mean of that adjacent unmitigated row; "added" is the paired
difference at the median. The variant was slower in 99.8–100 % of pairs
in every row of both phases.

| Crossing | `0x0a201205`: control → after (mean); added | `0x0a201211`: control → after (mean); added |
| --- | --- | --- |
| System call + VERW on exit | 20.39 → 21.94 ns; +1.56 | 21.25 → 168.94 ns; +147.75 |
| System call + safe RET (one kernel return) | 20.39 → 44.45 ns; +23.47 | 20.39 → 38.84 ns; +18.46 |
| System call + IBPB and fill on entry | 20.39 → 213.74 ns; +192.05 | 20.85 → 263.04 ns; +240.57 |
| **System call, policy A**: safe RET + VERW | 20.39 → 44.01 ns; +23.63 | **20.46 → 189.10 ns; +168.25** |
| **System call, policy B**: IBPB on entry + VERW | 20.39 → 213.94 ns; +192.20 | **21.14 → 408.01 ns; +381.75** |
| Round trip + IBPB and fill at each switch only | 158.89 → 542.90 ns; +381.75 | 160.32 → 627.63 ns; +466.11 |
| **Round trip, policy A** + IBPB at each switch | 158.90 → 586.51 ns; +424.95 | **160.47 → 984.50 ns; +820.63** |
| **Round trip, policy B as planned** | 159.56 → 928.52 ns; +766.32 | **162.07 → 1,348.52 ns; +1,183.13** |
| Round trip, policy B reusing the entry IBPB (candidate) | 158.22 → 546.90 ns; +384.72 | 160.45 → 921.78 ns; +758.49 |

The unmitigated controls moved by at most 1.9 ns (mean) between the
phases. The old rows stay close to the morning's run: the other-space
switch block took 156.6–157.6 ns (morning 160.35), and the cross-core
round trips moved by about 4 ns (other core 84.7–85.6 ns block mean
against 80.35; SMT sibling 39.6–39.7 against 43.54). The system-call
block took 19.26 ns against 20.39 ns in the morning's build;
*inference:* code placement, as in the guest.

Derived from the tables:

- **With the TSA microcode, VERW dominates policy A's system call.**
  Policy A rose from 44 to 189 ns, about nine times the unmitigated call;
  VERW on exit accounts for about 148 ns of it (call 5). Policy B rose to
  408 ns. Policy A stays the cheaper policy, at less than half of B.
- **A policy-A round trip into another address space now costs about
  one microsecond** (984.5 ns, 6.1 times the unmitigated 160 ns); policy
  B as planned 1,349 ns, and the reuse candidate 922 ns. *Inference:* of
  the 398 ns that policy A's round trip rose between the phases, two
  VERW exits (about 2 × 148 ns) and the dearer IBPB at the two switches
  (+84 ns in the IBPB-only row) account for about 380 ns.
- **The extended IBPB costs more inside a path than alone.** Alone it rose
  by 8.8 ns and with its fill by 23.8 ns, but on a system-call entry the
  IBPB with fill added 48.5 ns more than before, and at the switches
  about 42 ns more per IBPB. *Inference:* branches predicted afresh after
  the barrier; the rows do not isolate it.
- **The safe-RET system call became 5 ns cheaper** (+23.47 → +18.46 ns)
  while its parts did not change. The cause is unknown; one boot.
- **On the old microcode the guest overstated the round trips.** Policy
  A's system call took 44.0 ns here against 42.4–59.1 ns in the guest;
  policy A's round trip 586.5 ns against 666–709 ns. *Inference:* the
  difference is the guest's nested paging, as above, and its dearer MSR
  writes.

**Against the yardstick** (1 % of a 1 µs request, the
[threshold above](#the-verdicts-threshold-and-workload)), from this boot's
means, before against the adjacent unmitigated control. The smallest
batch is the number of requests over which one crossing must be spread
to stay at 10 ns per request.

| Crossing (bare metal) | `0x0a201205` after (mean); batch | `0x0a201211` before → after (mean) | Share of 1 µs | Break-even rate per core | Smallest batch at 10⁶/s, before → after |
| --- | --- | --- | --- | --- | --- |
| System call, policy A | 44.0 ns; 5 | 20.5 → 189.1 ns | 18.9 % | 52,900/s | 3 → 19 |
| System call, policy B | 213.9 ns; 22 | 21.1 → 408.0 ns | 40.8 % | 24,500/s | 3 → 41 |
| Round trip, policy A | 586.5 ns; 59 | 160.5 → 984.5 ns | 98.5 % | 10,200/s | 17 → 99 |
| Round trip, policy B as planned | 928.5 ns; 93 | 162.1 → 1,348.5 ns | 135 % | 7,400/s | 17 → 135 |
| Round trip, policy B reusing the entry IBPB (candidate) | 546.9 ns; 55 | 160.5 → 921.8 ns | 92.2 % | 10,800/s | 17 → 93 |

With the microcode a kernel between hostile applications needs on this
CPU, no mitigated crossing fits on every request at a million requests
per second. A policy-A system call needs a batch of about twenty
requests, and a policy-A round trip to a service in another address
space about a hundred: one such round trip costs about as much as a
whole 1 µs request. The batch column compares two things that must not
be mixed up: "before" is the unmitigated control on the new revision
(three and seventeen), and "after" the mitigated crossing on it. Against
the same crossing on the old microcode, the policy-A batches went from
five to nineteen and from fifty-nine to ninety-nine; that microcode
leaves TSA open.

**Limits of this run.**

- One boot of one build. The guest showed address-space rows varying up
  to 1.4 times between boots; this run cannot show that spread.
- Phase 2 follows phase 1 in the same boot, so the difference between
  the phases mixes the microcode with the order of the runs. The
  unmitigated controls moved by at most 1.9 ns, which suggests the order
  matters little on those paths (*inference*).
- Only the three measured processors were loaded; a kernel would load
  all sixteen. The core clock and boost state were not recorded.
- The probe's paths are minimal, as in the guest: one kernel function
  return per system call, no indirect branches, so no retpolines.
- The run times VERW and IBPB; that they clear or flush anything is
  AMD's statement and Linux's reliance, not something the probe tests.
- The rows assume hostile domains may follow each other on a core without
  a cache flush, as the R25 verdict does until the owner answers the
  [threat-model question](../../research/security/application.md#threat-model-question-for-the-synthesis).

## Review of 2026-12-08

The owner's second review of the staged loader, by a model that had not
written the code, raised twelve findings. All twelve held when checked
against the code, Linux v7.3 and the reports. The fixes are in this
revision (`.text a062c0fb…`), which has run only in the guest. The
bare-metal figures above come from the earlier build (`.text
c262e752…`, file `440387e7…`, kept outside the repository), and stay
tied to it: on 2026-12-08 the owner answered "A", no re-run now
([answer](../../research/security/application.md#open-owner-questions)).
*Inference from the evening's report, not a re-measurement:* none of
the six code faults below occurred in that run. Every load took, the
processor count and the file read succeeded, `SPEC_CTRL` was restored
and read back in both phases, and the firmware had no task register.

| Finding | Fix | Evidence |
| --- | --- | --- |
| 1. A load that changed some processors and then failed on another ended as a clean refusal, exit 0 | `ucode::change` and a new `Decision::Partial`: a processor whose level changed, or whose accepted write could not be read back, makes the run incomplete with its own final line naming those processors; a refusal that changed nothing stays `REFUSED` | Native tests failed first on a stub (six of them); guest boot 3 (P1) |
| 2. A failed `GetNumberOfProcessors` left the count at 1, so no second processor was measured or loaded and the run could complete | `ap_targets` asks for a checked count and fails on an error; the header prints the count as unknown | Guest boot 4 (P2) |
| 3. A failed `SPEC_CTRL` restore after the first write only skipped the timing row; the handover still reported success | The original value is kept for restoring from the first accepted write until a restore is read back; `release` retries, and a failed restore fails the handover. The skipped row now names its own cause | Guest boots 5 and 9 (P3) |
| 4. Every failure to open the file read as "no microcode file", and a read error ended as a complete run | `ucode::FileError`: only `EFI_NOT_FOUND` counts as absent; every other firmware failure keeps its status and makes the run incomplete | A native test failed first on a stub; guest boot 6 (P4) |
| 5. A later `take` always reused the first take's task register, even if the firmware had loaded another since | `handover::task_register`: only the selector the probe left behind means "none"; a new selector is the firmware's; the probe's selector over a busy TSS in the firmware's GDT declines the take | `handover_test.rs`, five tests: three failed first on a stub, and a copy with the old rule fails two. Not booted: the guest firmware has no task register, so a boot shows only the case every boot already runs |
| 6. Firmware descriptor tables were read as aligned `u64`s | Unaligned reads and writes (`read_desc`, `write_desc`) in all three places: the IDT copy for #GP recovery, the IST scan, the TSS busy bit | Fixed by construction, not exercised: no firmware here places its tables unaligned |
| 7. `ucode_tool check` accepted files larger than the probe's buffer | `ucode::fits` and `FILE_MAX` shared by both; the tool refuses before parsing and uses `boot_writes` | A native test failed first on a stub; the old tool said "would be written" for a 524,289-byte file, the new one refuses it (exit 1) and still accepts 524,288 bytes |
| 8. The README's comparison with Linux omitted its signing-cutoff filter | Described under [Microcode loader](#microcode-loader-2026-12-07-r25) | `get_cutoff_revision` and `verify_patch` in v7.3 `amd.c` |
| 9. The other thirteen processors were said to stay at `0x0a201205` | Their levels during the run are stated as unknown | The probe read only three |
| 10. The security note still said the probe loads no microcode, VERW with the fix was unmeasured, the bare-metal run was pending and the LFENCE bit was never read | Those statements are dated as guest-only or pre-loader and point to the bare-metal verdict | The evening report |
| 11. "58 times" and the batch sizes did not name their baselines | The ratio is labelled as one of the timed rows, with the 142 ns increase over the bare call; both batch comparisons are named | The table above |
| 12. The `.text` hash does not cover the approved digest or the report strings | File hashes are recorded for boot media; see build identifiers | The measured file's hash, `440387e7…` |

**Guest boots** (2026-12-08, 07:41–07:45, 11.5–11.9 GB free, no
compiler running; expected lines written before each build,
[log](results/2026-12-08-ucode3-vm-log.txt)):

| Boot | Build | Outcome |
| --- | --- | --- |
| 1, 2 | Clean `f0d27271…`, real file, no file | `REFUSED` and `== done: phase 1 only …`, exit 33; `== done ==`, exit 33. Superseded by 7 and 8 |
| 3 | P1: the not-newer check bypassed and the boot processor's read-back reported as the patch | `PARTIAL`, the boot processor alone listed as changed, `== incomplete: partial microcode update …`, exit 35 |
| 4 | P2: the processor count fails | `second processors could not be listed: GetNumberOfProcessors failed`, no load, no second processor, exit 35 |
| 5 | P3: both `SPEC_CTRL` restore checks reported as failed | Handover failed with `SPEC_CTRL NOT restored`, no load, exit 35. The timing row read "skipped: the MSR write was refused", which was wrong (the write was accepted), so the reason was fixed and P3 booted again |
| 6 | P4: opening the file reported as `EFI_DEVICE_ERROR` | `opening the file failed (EFI status 0x8000000000000007) …; the run is incomplete`, phase 1 complete, exit 35 |
| 7, 8 | Clean `a062c0fb…`, real file, no file | As boots 1 and 2, with the `SPEC_CTRL` row timed |
| 9 | P3 on `a062c0fb…` | The row reads "skipped: the write was accepted, but the original value was not restored and read back"; otherwise as boot 5 |

After each plant the probe's sources compared byte-equal to the clean
copy, and the final rebuild is back at `.text a062c0fb…`.

**What still needs bare metal:** that the fixed build loads and measures
as the earlier one did. A second bare-metal boot with it is a suggestion
of the orchestration session only; it needs the owner's word.
