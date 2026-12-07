# Security against hostile applications: findings

Status: first session 2026-12-07, on leaks through shared hardware (R25,
R26, I19). Sources were read on that date; claims cite the source, and
statements marked *inference* are this project's reasoning. The other deep
angles (I17, R27, R28, R29) are still at the lead stage in
[application.md](application.md#leads-to-verify). Project-specific
candidates and the verdict are in
[application.md](application.md#shared-hardware-leaks-on-the-workstation-r25-r26-i19).

The machine in question is the workstation's Ryzen 7 5800X3D. Its CPUID
reports family 19h, model 21h, stepping 2 (Zen 3), two threads per core,
and one 96 MiB, 16-way L3 shared by all sixteen threads
([lab inventory](../../environment.md#cpu-security-features-observed-2026-12-07)).

## Speculative and shared-core leaks on Zen 3 (R25)

AMD's bulletins and Linux v7.3's hardware-vulnerability documentation and
code ([`c03c1a14`][linux73]) give this picture for family 19h. *Zen 3* is
"yes" only where the source names Zen 3, family 19h or Ryzen 5000 desktop
("Vermeer") parts.

| Issue | Zen 3 | Mitigation | Where it runs |
| --- | --- | --- | --- |
| Spectre v1, bounds-check bypass | Yes: Linux marks every CPU outside its no-speculation list ([common.c][linux73]) | LFENCE, index masking or speculative load hardening at bounds checks the attacker controls | Compiler and kernel code |
| Spectre v2, branch target injection (CVE-2017-5715, AMD-SB-1036) | Yes; LFENCE/JMP "may not sufficiently mitigate" it on Ryzen 5000 desktop ([SB-1036][sb1036]) | Generic retpoline in the kernel, since Automatic IBRS is a Zen 4 feature ([commit e7862eda][autoibrs]); IBPB between hostile processes; STIBP for sibling threads | Build time; address-space switch; SMT |
| IBPB leaves return predictions (CVE-2022-23824, AMD-SB-1040) | Yes, Zen 3 added 2022-12-06 ([SB-1040][sb1040]) | After each IBPB, overwrite the return predictor with 32 calls; "On Zen < 4" this "must … be done in addition to IBPB" ([rsb.rst][rsb]) | Address-space switch |
| Speculative Store Bypass, Spectre v4 (CVE-2018-3639) | Yes ([common.c][linux73]) | SSBD, a per-thread bit; Linux enables it only for tasks that ask | Context switch, per task |
| Predictive Store Forwarding | Within one address space only: "PSF speculation cannot occur across address spaces", and the predictor is flushed on privilege changes and "partitioned amongst SMT threads" ([AMD PSF][psf]) | PSFD or SSBD; AMD "recommends leaving" PSF enabled | Per thread; matters only for software sandboxes |
| Speculative Return Stack Overflow, "Inception" (CVE-2023-20569, AMD-SB-7005) | Yes: "AMD Zen, generations 1-4" ([srso.rst][srso]); the paper finds IBPB "not a sufficient mitigation against INCEPTION on Zen 3 and Zen 4" without new microcode ([Trujillo et al.][inception]) | Linux default "safe RET": untraining on every kernel entry (`UNTRAIN_RET`), then a safe return for every function return in the kernel; or IBPB on every entry, which on Zen 3 also fills the return predictor; with the microcode, IBPB at process switch also covers user to user | Every kernel entry and every return inside the kernel; address-space switch |
| Transient Scheduler Attacks (CVE-2024-36350, CVE-2024-36357, AMD-SB-7029) | Yes: "Vermeer" is fixed by "ComboAM4v2PI 1.2.0.E + OS Updates (2025-01-22)" ([SB-7029][sb7029]) | VERW with a memory operand, effective only after the TSA microcode; Linux recognises it by microcode revision, at least `0x0a201211` for model 21h stepping 2 ([amd.c][linux73]) | Every return to user mode; before idle when SMT is on |
| SQUIP, scheduler-queue contention (CVE-2021-46778, AMD-SB-1039) | Yes, on Zen 1–4 "that use simultaneous multithreading" ([SB-1039][sb1039]) | No hardware fix; AMD recommends constant-time code | Only by not sharing a core |
| Branch Type Confusion, Retbleed, cross-thread return prediction, Zenbleed | No for Zen 3 ([AMD-SB-1037][btc] and its BTC guidance, rev. 3.0; [cross-thread-rsb.rst][linux73]; [SB-7008][sb7008]) | None | — |
| Meltdown, MDS, L1TF | No: AMD states its processors are not susceptible, and Linux marks all AMD families `NO_MELTDOWN`, `NO_MDS`, `NO_L1TF` ([AMD][amd-sec]) | No page-table isolation or buffer clearing for these | — |

Four further entries are recorded but give the kernel nothing to do. Two
TSA companions (CVE-2024-36348, CVE-2024-36349) leak control-register
and `TSC_AUX` values, and AMD plans no fix for "Vermeer". A
scheduler-contention variant through REP string loops (AMD-SB-7069,
2026-08-12) applies to "all 'Zen' processors" and has only a
constant-time-code remedy. Collide+Power (CVE-2023-20583, AMD-SB-7006)
can amplify power-related signals; AMD names the core-boost disable bit.
The authors observed it through direct energy readings (RAPL), which
"all modern operating systems" now keep from unprivileged users, and
through frequency throttling, the only signal left to an unprivileged
attacker, which turning off boost removes at a performance cost
([Collide+Power][collidepower]). A flaw in Linux's safe-RET
interrupt handling (AMD-SB-7061, 2026-08-06) was shown on Zen 1 and 2
and "could also" affect Zen 3. No AMD document read says Zen 3 has an
L1 data cache flush command; the APM (rev. 3.38, §3.2.9) lists only
`SPEC_CTRL` and `PRED_CMD` for speculation control.

**Costs.** Published costs exist for parts of the mitigations on other
Zen 3 desktop chips, not for a complete crossing on the 5800X3D.

- On a Ryzen 5 5600G with microcode `0xa50000c`, older than the
  Inception fix, IBPB on every kernel entry cost 35.05 % (one core) and
  29.35 % (all cores) in UnixBench, and one IBPB took a median 738 cycles
  ([Trujillo et al., Table 2][inception]).
- On a Ryzen 5 5600X, one IBPB took 808 cycles and one fill of the
  return predictor 94 cycles ([Behrens 2022, Tables 2.2, 2.6,
  2.7][behrens]).

- SRSO on a Zen 3 server (EPYC 7763), from benchmark sites rather than
  papers: the IBPB-on-entry mode "showed the worst performance
  penalties", hitting compilation and databases and leaving rendering
  unchanged ([Phoronix][phoronix-srso], secondary). Tom's Hardware's
  table of the same runs gives up to 54 % lower MariaDB throughput and a
  29 % slower Linux kernel build, but mixes the modes
  ([Tom's Hardware][toms-srso], secondary).
- IBPB on every entry cost 93.1–239.2 % on Zen 1 and 2 in the same
  table ([Trujillo et al.][inception]).
- SSBD: under 5 % "on most benchmarks", an Intel figure that Swivel cites
  ([Narayan et al., §6.2][swivel]).
- No measurement was found for VERW, retpoline or STIBP on Zen 3.

## What partitioning and flushing can close (R25)

Ge, Yarom, Chothia and Heiser define *time protection* as the OS
abstraction against timing channels between security domains
([EuroSys 2019][ge19]). Its requirements: flush core-local state on a
domain switch "unless the hardware supports partitioning such state";
partition shared caches by colouring; give each domain its own kernel
image; access shared kernel data deterministically; pad each switch to
its worst-case time; and partition interrupts. Threads on one core "are
thus inherent" channels, so SMT is off or both threads belong to one
domain.

- **Measured, on 2013 hardware.** On a Haswell Core i7-4770 (8 MiB L3)
  an unpadded protected domain switch cost about 30 µs against 271 µs
  for a full cache flush; against a 10 ms time slice that is "only about
  0.3%", and a full flush about 3 %. Padding the switch to its worst
  case, 58.8 µs, takes about 0.59 % of such a slice. Splash-2 programs
  given half the cache colours and time-shared slowed by 2.76 % on
  average without padding and 3.38 % with it, and by 11 % at worst.
  Colouring the L3 closed a cross-core Prime+Probe attack on GnuPG.
- **What x86 left open.** On their Haswell, x86 "has no instruction for
  selectively flushing L1 caches"; the authors' software flush was "brittle and
  potentially incomplete". A small channel remained through the data
  prefetcher and the instruction prefetcher, "which cannot be disabled".
  No mainstream hardware partitioned interconnect bandwidth, and Intel's
  bandwidth limits were "insufficient for preventing covert channels".
- **Hardware support elsewhere.** Wistoff et al. added a `fence.t`
  instruction to the CVA6 RISC-V core that clears all core-local state
  for about 320 extra cycles, with similar chip area
  ([DATE 2021][wistoff21]). The seL4 proof of time protection now
  targets that core, "a single-core system with no hardware-level
  multithreading" ([Buckley et al. 2023][buckley23]); its x86 and Arm
  implementations are "initial, unverified", and the code sits on
  experimental branches of seL4's proof repository, not in a release
  ([project page][tp-project]).
- **Survey conclusion.** Securing shared hardware "will require improved
  hardware support for partitioning hardware"
  ([Ge et al., JCE 2018][ge18]).

Some later Intel CPUs flush the L1 data cache by command, which Linux
uses ([L1D flushing][l1d-flush]); that alone resets neither the L1
instruction cache nor the prefetchers.

**On Zen 3.** AMD's Platform Quality of Service lists family 19h with L3
allocation masks per class of service and bandwidth limits in 1/8 GB/s
steps ([AMD 56375 rev. 1.02][amd-pqos]). The masks "do not have to be
contiguous and may overlap", and software "should not rely on" a bit
being a way. Bandwidth limits are upper bounds that "do not ensure" the
bandwidth. On Intel, way partitioning alone did not stop a process from
hitting lines in ways it does not own; CATalyst pinned secret pages and
forbade sharing to close the channel, at 0.7 % on SPEC
([Liu et al., HPCA 2016][catalyst]).

*Measured locally* (CPUID under Windows, 2026-12-07): the L3 has 16 ways
and 98,304 sets of 64-byte lines. With 4 KiB pages that is at most 1,536
page colours. CPUID gives the geometry but not how physical addresses
map to slices and sets; no source read documents that mapping.
*Inference:* colouring the L3 would need evidence that two domains'
pages land in disjoint sets; allocation masks would need a check that a
domain cannot hit lines another domain filled, as CATalyst found on
Intel. A full cache flush scales with 96 MiB rather than Haswell's 8 MiB. Windows reports the
allocation-enforcement feature bit but hides the details, so whether
the 5800X3D enforces L3 masks needs a check on bare metal.

## Confidentiality in one shared address space

This bears on the [wall-less path](../isolation/application.md#option-d-two-application-paths),
where selected apps share one address space without hardware walls.

- **Swivel's reach on Zen 3.** Swivel hardens WebAssembly against the
  branch, branch-target and return predictors. It "does not address
  Spectre-STL" and leaves it to SSBD ([Narayan et al., §6.2][swivel]).
  It was evaluated on Intel Skylake and Tiger Lake only. Its software
  variant clears the branch-target buffer at each sandbox crossing; its
  CET variant needs Intel CET and MPK. The deterministic software variant
  added 47.3 % to execution time on average (geometric mean, §5.1),
  which for fixed work is about 68 % of the original throughput.
- **PSF can defeat a loaded mask.** AMD's whitepaper gives the example
  of "a software sandbox that implements protection for Spectre v1 by
  masking an array index": PSF can mispredict "the load of the array
  mask", "thus bypassing the Spectre v1 protection mechanism". A mask
  encoded as an immediate involves no such load. PSFD turns PSF off; it
  is a separate control from SSBD, which Swivel assumes against store
  bypass, though SSBD also stops PSF. AMD concludes that "where
  isolation is required, techniques such as address space isolation are
  preferred over software sandboxing" ([AMD PSF][psf]).
- **Zen 3 cannot fully flush its branch predictor from software.**
  "Zen 3 and Zen 4 do not provide hardware support for a full flush of
  the branch predictor, requiring mitigations at the microcode level"
  ([Trujillo et al.][inception]); AMD's microcode extends IBPB
  ([SB-7005][sb7005]), and on Zen 3 a return-predictor fill must follow
  it ([rsb.rst][rsb]). IBPB is a write to a privileged register.
- **Production runtimes.** Wasmtime masks table and `br_table` indices
  and heap checks for dynamic memories; its default memories rely on
  guard pages and have no bounds checks to mask. "Mitigating Spectre
  continues to be a subject of ongoing research"
  ([Wasmtime security][wasmtime-sec]). Cloudflare Workers run many
  tenants per process, say "no one has 'fixed' Spectre", and rely on
  removing timers and multithreading, moving suspicious tenants into
  their own process, and reshuffling memory
  ([Cloudflare 2020][cloudflare], secondary). That "does not stop
  attacks; it only makes them slower".
- **Compiler defences protect trusted code, not hostile neighbours.**
  Blade (POPL 2021) covers only the branch-direction variant, for
  constant-time WebAssembly crypto. Ultimate SLH (USENIX Security 2023)
  covers variant 1 and assumes no mispredicted indirect branches or
  returns. LLVM's load hardening costs 10–50 %, mostly under 30 %, and
  does not cover variant 2 ([LLVM SLH][llvm-slh]). Serberus (S&P 2024)
  covers all known variants at 21.3 % for constant-time crypto, but
  needs Intel CET and other Intel controls, and excludes the sandbox
  model ([Mosier et al.][serberus]).
- **Memory protection keys.** Compiler tables list PKU for Zen 3 ([GCC
  `znver3`][gcc-x86]), but CPUID under Windows on the workstation does
  not report it; no AMD document read says whether AMD enforces key
  permissions on speculative loads. On Intel Skylake, Meltdown-PK
  bypassed key-based isolation ([Canella et al. 2019][canella19]).
- **Proposed hardware.** HFI (ASPLOS 2023) would add in-process
  isolation with 0–2 % tail-latency cost for Spectre protection, in
  simulation; no shipping CPU has it ([Narayan et al.][hfi]).

*Inference:* no published and evaluated set of mitigations keeps mutually
hostile programs in one address space confidential on Zen 3. The
closest, Swivel's software variant, adds 47 % to execution time on
average, was never evaluated on AMD, and leaves store bypass and PSF to
separate controls. A conservative policy therefore treats everything the
shared address space maps readable as exposed; whether a given byte can
be recovered depends on the generated code and an observable channel.

## GPU leaks between clients (R26)

No source read tested an RTX 3070 Ti. The nearest tested parts are other
Ampere GeForce cards.

- **LeftoverLocals (CVE-2023-4969).** A later GPU kernel could read the
  on-chip local memory a previous one left behind, up to about 5.5 MB per
  invocation on an AMD Radeon RX 7900 XT. Apple, Qualcomm and AMD parts
  were affected ([Trail of Bits 2024][leftoverlocals]). CERT/CC lists
  NVIDIA as not affected, with NVIDIA's statement "we are not affected by
  this issue" ([VU#446598][cert-446598]).
- **Video memory left by another process.** CUDA's `cudaMalloc` says
  "the memory is not cleared" ([CUDA runtime][cuda-malloc]). NVIDIA's
  open Linux kernel module scrubs memory on free for a chip list that
  includes GA104, and turns that off for, among others, Windows outside
  compute-only mode "because the OS manages FB" ([open-gpu-kernel-modules
  `f6913565`][nv-scrub]); that is source code, not a documented promise.
  On Windows, Direct3D 12 states that memory from other processes "still
  needs to be zeroed" ([D3D12_HEAP_FLAGS][d3d12-heap]). In 2014,
  NVIDIA and AMD drivers did not clear newly allocated pages, and leftover
  browser textures revealed visited pages ([Lee et al., S&P
  2014][lee14]). CVE-2024-0089 (2024) disclosed "information from a
  previous client" in NVIDIA's Windows driver ([NVD][cve-2024-0089]); its
  bulletin was not readable.
- **An L2 channel under time-slicing.** Invalidate+Compare
  fingerprinted websites and recovered keystroke timing across
  time-sliced contexts through the L2 cache of RTX 3060, 3080 and 4060
  cards, with driver 535.113.01, then the latest; a GPU context switch
  flushed the L1 caches but not the L2 ([Zhang et al., USENIX Security
  2024, §§2.3, 5][invalidate-compare]). It did not test flushing the L2.
  A TLB covert channel was shown across MIG partitions on A30 and A100
  data-centre cards, after the TLBs of Turing and Ampere cards including
  the RTX 3060 and 3080 were reverse-engineered ([TunneLs, CCS
  2023][tunnels]); no source read shows a TLB channel between
  time-sliced GeForce clients. Earlier work used memory-allocation queries
  and performance counters; NVIDIA then restricted the counters to
  administrators ([Naghibijouybari et al., CCS 2018][rendered];
  [CVE-2018-6260][cve-2018-6260]). GPU.zip leaks pixels through graphics
  data compression, including on an RTX 3060 Laptop, within one browser
  ([Wang et al., S&P 2024][gpuzip]).
- **What NVIDIA offers.** The RTX 3070 Ti has no hardware partitioning
  (MIG): NVIDIA's table lists Ampere data-centre parts such as the A100
  and A30, and among workstation cards only the RTX PRO 6000 Blackwell
  editions ([MIG][mig]). MPS clients "have
  fully isolated GPU address spaces" but share faults, and MPS runs only
  on Linux and QNX ([MPS][mps]).

*Inference:* between hostile clients on this card, an OS with its own
driver must at least zero video memory before reuse and keep performance
counters and memory-usage queries privileged. Nothing documented closes
the L2 channel between time-sliced clients, and a TLB channel there is
untested; the remaining options are not to share the GPU between
mutually hostile clients in
time, or to flush at an unmeasured cost.

## Sources

AMD documents were read on amd.com unless noted; Linux at tag v7.3,
commit `c03c1a14507d` (2026-10-18).

- AMD. [AMD-SB-1036][sb1036] (2022-03-08), [AMD-SB-1039][sb1039] (rev.
  2023-12-18), [AMD-SB-1040][sb1040] (rev. 2022-12-06),
  [AMD-SB-7005][sb7005] (rev. 2024-12-05), [AMD-SB-7008][sb7008],
  [AMD-SB-7029][sb7029] (2025-07-08). [Security Analysis of AMD Predictive
  Store Forwarding][psf] (August 2023 update). [Technical Guidance for
  Mitigating Branch Type Confusion (rev. 3.0, 2022-11-08), linked from
  [AMD-SB-1037][btc]. [Product security page][amd-sec]. AMD64 APM vol. 2, 24593 rev. 3.38, §3.2.9,
  read from a mirror. [AMD64 Platform Quality of Service
  Extensions][amd-pqos], 56375 rev. 1.02 (2020), read from a mirror.
- Jonathan Behrens (MIT PhD thesis, 2022). [Understanding and Improving
  the Performance of Mitigating Transient Execution Attacks][behrens],
  Tables 2.2, 2.6, 2.7. Andreas Kogler et al. (USENIX Security
  2023). [Collide+Power][collidepower], authors' site.
- Linux v7.3: [Documentation/admin-guide/hw-vuln/][linux73] (`srso.rst`,
  `rsb.rst`, `cross-thread-rsb.rst`, `spectre.rst`),
  `arch/x86/kernel/cpu/{amd.c,bugs.c,common.c}`. Commit
  [e7862eda309e][autoibrs], "x86/cpu: Support AMD Automatic IBRS".
- Daniël Trujillo, Johannes Wikner and Kaveh Razavi (USENIX Security
  2023). [Inception: Exposing New Attack Surfaces with Training in
  Transient Execution][inception].
- Qian Ge, Yuval Yarom, Tom Chothia and Gernot Heiser (EuroSys 2019).
  [Time Protection: the Missing OS Abstraction][ge19], §§3–6, Tables 2,
  6, 8. Qian Ge, Yuval Yarom, David Cock and Gernot Heiser (J.
  Cryptographic Engineering 8(1), 2018). [A survey of microarchitectural
  timing attacks and countermeasures on contemporary hardware][ge18].
- Nils Wistoff, Moritz Schneider, Frank Gürkaynak, Luca Benini and Gernot
  Heiser (DATE 2021). [Microarchitectural Timing Channels and their
  Prevention on an Open-Source 64-bit RISC-V Core][wistoff21]. Scott
  Buckley, Robert Sison et al. (arXiv 2310.17046, 2023). [Proving the
  Absence of Microarchitectural Timing Channels][buckley23]. [Trustworthy Systems: time
  protection][tp-project].
- Fangfei Liu et al. (HPCA 2016). [CATalyst: Defeating Last-Level Cache
  Side Channel Attacks in Cloud Computing][catalyst].
- Shravan Narayan et al. (USENIX Security 2021). [Swivel: Hardening
  WebAssembly against Spectre][swivel], §§3, 6.2. Shravan Narayan et al.
  (ASPLOS 2023). [Going beyond the Limits of SFI: Flexible and Secure
  Hardware-Assisted In-Process Isolation with HFI][hfi].
- [Wasmtime security documentation][wasmtime-sec], "Spectre". Kenton
  Varda (Cloudflare blog, 2020-07-29). [Mitigating Spectre and Other
  Security Threats: The Cloudflare Workers Security Model][cloudflare].
- [LLVM Speculative Load Hardening][llvm-slh]. Nicholas Mosier, Hamed
  Nemati, John C. Mitchell and Caroline Trippel (IEEE S&P 2024).
  [Serberus][serberus]. [GCC x86 options][gcc-x86]. Claudio Canella et
  al. (USENIX Security 2019). [A Systematic Evaluation of Transient
  Execution Attacks and Defenses][canella19], §4.6.
- Secondary: Michael Larabel (Phoronix, 2023-08-15). [AMD Inception
  benchmarks][phoronix-srso]. Tom's Hardware (2023-08-16). [AMD's
  Inception fix][toms-srso].
- Trail of Bits (2024-01-16). [LeftoverLocals][leftoverlocals]. CERT/CC
  [VU#446598][cert-446598]. NVD [CVE-2018-6260][cve-2018-6260] and
  [CVE-2024-0089][cve-2024-0089].
- NVIDIA. [CUDA runtime, `cudaMalloc`][cuda-malloc] (v13.5).
  [open-gpu-kernel-modules at `f6913565`][nv-scrub],
  `src/nvidia/src/kernel/gpu/mem_mgr/arch/maxwell/mem_mgr_gm107.c`.
  [MPS: when to use MPS][mps]. [MIG supported GPUs][mig]. Microsoft.
  [D3D12_HEAP_FLAGS][d3d12-heap].
- Sangho Lee, Youngsok Kim, Jangwoo Kim and Jong Kim (IEEE S&P 2014).
  [Stealing Webpages Rendered on Your Browser by Exploiting GPU
  Vulnerabilities][lee14]. Hoda Naghibijouybari, Ajaya Neupane, Zhiyun
  Qian and Nael Abu-Ghazaleh (CCS 2018). [Rendered Insecure][rendered].
  Zhenkai Zhang et al. (USENIX Security 2024).
  [Invalidate+Compare][invalidate-compare]. Zhenkai Zhang, Tyler Allen,
  Fan Yao et al. (CCS 2023). [TunneLs for Bootlegging][tunnels]. Yingchen Wang et al. (IEEE
  S&P 2024). [GPU.zip][gpuzip].

[amd-pqos]: https://kib.kiev.ua/x86docs/AMD/MISC/56375_1.02_PUB.pdf
[amd-sec]: https://www.amd.com/en/resources/product-security.html
[autoibrs]: https://github.com/torvalds/linux/commit/e7862eda309ecfccc36bb5558d937ed3ace07f3f
[behrens]: https://pdos.csail.mit.edu/papers/behrensj-phd-thesis.pdf
[btc]: https://www.amd.com/en/resources/product-security/bulletin/amd-sb-1037.html
[buckley23]: https://arxiv.org/abs/2310.17046
[canella19]: https://www.usenix.org/system/files/sec19-canella.pdf
[catalyst]: https://trustworthy.systems/publications/nicta_full_text/8984.pdf
[cert-446598]: https://kb.cert.org/vuls/id/446598
[cloudflare]: https://blog.cloudflare.com/mitigating-spectre-and-other-security-threats-the-cloudflare-workers-security-model/
[collidepower]: https://collidepower.com/
[cuda-malloc]: https://docs.nvidia.com/cuda/cuda-runtime-api/group__CUDART__MEMORY.html
[cve-2018-6260]: https://nvd.nist.gov/vuln/detail/CVE-2018-6260
[cve-2024-0089]: https://nvd.nist.gov/vuln/detail/CVE-2024-0089
[d3d12-heap]: https://learn.microsoft.com/en-us/windows/win32/api/d3d12/ne-d3d12-d3d12_heap_flags
[gcc-x86]: https://gcc.gnu.org/onlinedocs/gcc/x86-Options.html
[ge18]: https://trustworthy.systems/publications/full_text/Ge_YCH_18.pdf
[ge19]: https://trustworthy.systems/publications/full_text/Ge_YCH_19.pdf
[gpuzip]: https://www.hertzbleed.com/gpu.zip/GPU-zip.pdf
[hfi]: https://www.cfallin.org/pubs/asplos2023_hfi.pdf
[inception]: https://www.usenix.org/system/files/usenixsecurity23-trujillo.pdf
[invalidate-compare]: https://www.usenix.org/system/files/usenixsecurity24-zhang-zhenkai.pdf
[lee14]: https://sangho2.github.io/papers/lee:gpu.pdf
[l1d-flush]: https://docs.kernel.org/admin-guide/hw-vuln/l1d_flush.html
[leftoverlocals]: https://blog.trailofbits.com/2024/01/16/leftoverlocals-listening-to-llm-responses-through-leaked-gpu-local-memory/
[linux73]: https://github.com/torvalds/linux/tree/v7.3/Documentation/admin-guide/hw-vuln
[llvm-slh]: https://llvm.org/docs/SpeculativeLoadHardening.html
[mig]: https://docs.nvidia.com/datacenter/tesla/mig-user-guide/supported-gpus.html
[mps]: https://docs.nvidia.com/deploy/mps/when-to-use-mps.html
[nv-scrub]: https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565/src/nvidia/src/kernel/gpu/mem_mgr/arch/maxwell/mem_mgr_gm107.c
[phoronix-srso]: https://www.phoronix.com/review/amd-inception-benchmarks
[psf]: https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/white-papers/security-analysis-of-amd-predictive-store-forwarding.pdf
[rendered]: https://www.cs.ucr.edu/~nael/pubs/ccs18.pdf
[rsb]: https://github.com/torvalds/linux/blob/v7.3/Documentation/admin-guide/hw-vuln/rsb.rst
[sb1036]: https://www.amd.com/en/resources/product-security/bulletin/amd-sb-1036.html
[sb1039]: https://www.amd.com/en/resources/product-security/bulletin/amd-sb-1039.html
[sb1040]: https://www.amd.com/en/resources/product-security/bulletin/amd-sb-1040.html
[sb7005]: https://www.amd.com/en/resources/product-security/bulletin/amd-sb-7005.html
[sb7008]: https://www.amd.com/en/resources/product-security/bulletin/amd-sb-7008.html
[sb7029]: https://www.amd.com/en/resources/product-security/bulletin/amd-sb-7029.html
[serberus]: https://arxiv.org/abs/2309.05174
[srso]: https://github.com/torvalds/linux/blob/v7.3/Documentation/admin-guide/hw-vuln/srso.rst
[swivel]: https://www.usenix.org/system/files/sec21-narayan.pdf
[tp-project]: https://trustworthy.systems/projects/timeprotection/
[toms-srso]: https://www.tomshardware.com/news/amds-inception-fix-causes-up-to-54-performance-drop
[tunnels]: https://casrl.ece.ucf.edu/wp-content/uploads/2023/05/2023-ccs.pdf
[wasmtime-sec]: https://docs.wasmtime.dev/security.html
[wistoff21]: https://trustworthy.systems/publications/full_text/Wistoff_SGBH_21.pdf
