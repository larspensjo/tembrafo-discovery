# Singularity (R05)

Singularity was a Microsoft Research operating system, begun in 2003, that
isolated **software-isolated processes (SIPs)** by language safety and
install-time verification instead of hardware address spaces, and connected
them only through statically checked message channels.
[Hunt and Larus (OSR 2007), §§1–2][osr07] This note records primary-source
findings for R05. The [isolation overview](research.md) compares Singularity
with the other isolation systems, and the
[application note](application.md) records what it changes for Tembrafo.

Project status (checked 2026-12-03): the Microsoft Research page states that
"this project has reached its conclusion"
([project page][msr-project]).

## Where each guarantee comes from

- **Language (Sing#, a C# extension, compiled by Bartok).** "SIPs rely on
  programming language type and memory safety for isolation, instead of
  memory management hardware" ([OSR 2007, §2.1][osr07]). "In most
  Singularity systems, the kernel and all SIPs reside in a single address
  space", with SIPs running at kernel privilege in the best case (§§3.1–3.2).
  Kernel objects are named by strongly typed opaque handles whose slots are
  "reclaimed only when a SIP terminates" (§3.1.2).
- **Install-time verification.** Programs ship as MSIL bytecode with a
  manifest. Before installation the system verifies "type and memory safety,
  absence of privileged-mode instructions, conformance to channel contracts,
  usage of only declared channel contracts", then compiles to native code
  (§2.3). Two redundant checkers verify ownership of exchange-heap blocks
  statically, one during compilation and one on the MSIL
  ([Fähndrich et al. (EuroSys 2006), §6][singsharp06]).
- **Hardware (optional).** Later work added **protection domains**: MMU
  address spaces in ring 0 or ring 3, each holding one or more SIPs, as "a
  defense-in-depth against potential failures in software isolation
  mechanisms" ([OSR 2007, §4.2][osr07]). Configurations range "from pure
  SIP to pure HIP", and the mapping of SIPs to domains "is determined by
  system policy configuration and can be changed by an administrator"
  ([MSPC 2006, §§1, 3][dpi06]).

Several guarantees need more than memory safety:

- **Sealed processes** ([Hunt et al. (EuroSys 2007), §§1.2, 2.1, 3.5][sealing07]).
  The system "prohibits dynamic code loading, self-modifying code,
  cross-process sharing of memory, and provides a process-limited kernel
  API". Its invariants are fixed code, state isolation, explicit
  communication and a closed API. Only two kernel calls affect another SIP:
  creating and stopping a child.
- **Exchange heap with single ownership** ([EuroSys 2006, §§2.1, 2.6][singsharp06]).
  Messages carry only exchangeable types in a shared exchange heap. Each
  block has at most one owner, and sending it is equivalent to deleting it
  from the sender's view.
- **Channel contracts** ([EuroSys 2006, §2.3][singsharp06] ·
  [OSR 2007, §3.5][osr07]). Each channel follows a state machine that the
  verifier checks. Every cycle in a contract must contain "at least one
  receive and one send action", which bounds queues so endpoints can
  preallocate their buffers. `switch receive` statements must cover every
  message a state allows.
- **Manifests for drivers** ([Spear et al. (EuroSys 2006), §§2–4][spear06]).
  A driver declares the I/O ports, memory ranges, interrupts and DMA
  channels it needs. The kernel checks at installation and again at start
  that each range can be assigned exclusively.

## Trusted base and what it leaves open

- **Trusted components.** The HAL, kernel and parts of the runtime form the
  trusted base ([MSR-TR-2005-135, §3.1][tr05], technical report). "Over 90%
  of the Singularity kernel is written in Sing#", but a significant portion
  of that is unsafe, and the garbage collector "accounts for 48% of the
  unsafe code"; about 6% of the kernel is C++ ([OSR 2007, §3][osr07]). Each
  SIP's runtime, including its garbage collector, is part of the TCB
  ([Spear et al., §1][spear06]).
- **The compiler is trusted.** "Currently, we trust that Bartok correctly
  generates safe code" ([EuroSys 2007, §3.1][sealing07]). The authors note
  that Bartok "is likely to contain bugs" that could "translate safe MSIL
  code into unsafe native code", and propose typed assembly language as the
  fix ([OSR 2007, §4.4][osr07]).
- **No unsafe code or FFI in applications.** "All untrusted code that runs
  in a SIP must be verifiably safe" ([MSPC 2006, §2][dpi06]). Applications
  must be expressible in verifiable MSIL, which makes it "impractical to port
  existing software written in C++" ([EuroSys 2006, §5.5][singsharp06]).
  Running unsafe code in its own hardware protection domain was proposed,
  but "we have not explored this possibility"
  ([Aiken et al. (MSPC 2006), §3][dpi06], workshop paper).
- **Gaps the authors name.**
  - Only hardware isolation can catch errors in "trusted, unsafe code" such
    as the runtime and garbage collector (MSPC 2006, §2.1).
  - The ownership checker does "not check exceptional program paths"
    ([EuroSys 2006, §6][singsharp06]).
  - Access control is discretionary: each server checks the principal its
    inbound channel speaks for ([OSR 2007, §3.6][osr07]).
  - Sealing requires more processes per request, which makes "resource
    accounting more difficult" ([EuroSys 2007, §4.1.4][sealing07]). No
    source read describes CPU or memory quotas or measures exhaustion, and
    none discusses side channels.
- **DMA is unprotected.** "The only unsafe aspect of the driver-device
  interface is DMA ... a misbehaving or malicious driver can program a
  DMA-capable device to overwrite any part of memory"
  ([MSR-TR-2005-135, §5][tr05]). The driver paper anticipates "that future
  architectures will provide DMA memory protection"
  ([Spear et al., §3.4][spear06]).

## Delegation, revocation and reclamation

- **Endpoints are capabilities.** "In Singularity, channel endpoints are
  capabilities" ([OSR 2007, §3.1][osr07]). A SIP receives endpoints from its
  manifest, from its parent at creation, or in messages. An endpoint can be
  sent only in a contract state where its next action is a send, which rules
  out a race on ownership statically ([EuroSys 2006, §2.6][singsharp06]).
- **No revocation primitive.** Authority ends when an endpoint is closed,
  explicitly or when its owner terminates; the peer then sees the channel
  closed ([EuroSys 2006, §2.5][singsharp06]).
- **Reclamation.** Each exchange-heap block records its owning process, and
  "a background clean-up thread" reclaims blocks owned by processes that no
  longer exist (§4.3). Because no SIP or the kernel holds references into
  another SIP's objects, a terminated SIP's pages can be freed without a
  garbage collection ([MSPC 2006, §2][dpi06]).
- **Drivers.** Each driver runs in its own SIP and reaches hardware only
  through `IoPortRange`, `IoMemoryRange`, `IoIrqRange` and `IoDmaRange`
  objects, which only the trusted driver runtime can construct. Drivers "can
  be stopped and restarted", but no restart experiment is reported
  ([Spear et al., §§1, 2.2, 3.1][spear06]).

## Costs

All results below come from AMD Athlon 64 single-core machines without
tagged TLBs. The first table used an Athlon 64 3000+ (1.8 GHz) against
FreeBSD 5.3, Linux 2.6.11 (Fedora Core 4) and Windows XP SP2
([MSPC 2006, §4, Table 1][dpi06]; OSR 2007 Table 1 reports the same values
without the ring-3 row).

| Cycles | ABI call | Thread yield | 1-byte message round trip | Create process |
| --- | --- | --- | --- | --- |
| Singularity SIP-Phys: SIPs in ring 0, paging off | 80 | 365 | 1,041 | 388,162 |
| Singularity HIP-R3: kernel domain in ring 0, application processes share one ring-3 domain | 304 | 638 | 2,580 | 830,999 |
| FreeBSD | 878 | 911 | 13,304 | 1,032,254 |
| Linux | 437 | 906 | 5,797 | 719,447 |
| Windows | 627 | 753 | 6,344 | 5,375,735 |

- **Hardware protection inside Singularity** ([MSPC 2006, §§4.1, 4.3][dpi06]).
  Turning on paging alone raised a one-byte inter-process message by 36%
  (1,041 to 1,415 cycles); ring 3 then raised the process-to-kernel call
  3.8-fold (80 to 304 cycles). Copying messages between ring-3 domains cost
  3.9–9.6 times more than passing them within one. On **WebFiles**, which
  replays SPECweb99 file reads through a client, file system and disk-driver
  SIP, execution took 6.3% more cycles with paging, 33.0% more in ring 3
  (HIP-R3) and 37.7% more with every SIP in its own ring-3 domain
  (HIP-R3-S), all against SIPs with paging disabled (SIP-Phys). Against
  SIPs with paging on (SIP-Page), the last two were 25.1% and 29.6%, which
  is the comparison relevant to an address-space-switch measurement. A
  single-process compile of the kernel paid about 2.5% for TLB misses in
  every paged configuration.
- **Language safety checks** (§4.4). Removing array-bounds, null and cast
  checks saved 4.5% of cycles on the compile and 4.7% on WebFiles.
- **Channels** ([EuroSys 2006, §6.1][singsharp06]). Sending and receiving a
  block cost "constant around 1200 cycles" from 1 byte to 64 KiB, because
  ownership moves without copying.
- **Whole system** ([EuroSys 2007, §5][sealing07]; Athlon 64 X2 3800+ at
  2 GHz with one core disabled). On a shortened, non-conformant SPECweb99
  run, Singularity sustained 244 concurrent connections against 519 for
  Windows Server 2003 R2 with IIS 6.0. Singularity was CPU-bound and spent
  48% of its CPU time on message dispatch and copying. Running Bartok's
  register allocator in a child SIP cost 10.9%. The paper's Table 8 reuses
  the FreeBSD, Linux and Windows cycle counts above exactly, so its hardware
  attribution for those baselines is uncertain.
- **Driver checks** ([Spear et al., §4.5][spear06]). Bounds checks on the
  `Io*Range` objects cost "less than 0.6%" on 512 MB of sequential disk
  reads.

## Later outcomes

- **Research kit.** The Singularity RDK 2.0 was released on CodePlex on
  2008-11-14 for "academic non-commercial use"
  ([archived CodePlex page, 2009-12-24][codeplex]).
- **Verve** ([Yang and Hawblitzel (PLDI 2010)][verve10]). A follow-on system
  verified "every assembly language instruction" of its trusted nucleus,
  with a TCB in which "none of our compilers" appear. It ran on a single
  processor without SIP-style isolation between applications, and its
  authors suggest an I/O MMU to protect against devices.
- **Helios** ([Nightingale et al. (SOSP 2009)][helios09]). Built on the
  RDK, Helios ran satellite kernels on an I/O card and on NUMA domains.
- **Midori.** Microsoft states that the codebase "evolved to become the
  Midori advanced-development OS project" which, "while never reaching
  commercial release", once powered a Microsoft search service
  ([project page][msr-project]).
- **What limited adoption.** The authors set aside "high performance and
  compatibility" and had to "rewrite or port every line of code"
  ([OSR 2007, §5.1][osr07]). Verifiable MSIL excluded C and C++, and the RDK
  licence was academic-only.

## Sources

- Galen C. Hunt and James R. Larus (ACM SIGOPS OSR 41(2), April 2007).
  [Singularity: Rethinking the Software Stack][osr07].
- Galen Hunt et al. (EuroSys 2007). [Sealing OS Processes to Improve
  Dependability and Safety][sealing07].
- Manuel Fähndrich et al. (EuroSys 2006). [Language Support for Fast and
  Reliable Message-based Communication in Singularity OS][singsharp06].
- Michael F. Spear et al. (EuroSys 2006). [Solving the Starting Problem:
  Device Drivers as Self-Describing Artifacts][spear06].
- Mark Aiken, Manuel Fähndrich, Chris Hawblitzel, Galen Hunt and James Larus
  (ACM SIGPLAN MSPC 2006, workshop). [Deconstructing Process
  Isolation][dpi06].
- Galen Hunt et al. (Microsoft Research, MSR-TR-2005-135, October 2005,
  technical report). [An Overview of the Singularity Project][tr05].
- Jean Yang and Chris Hawblitzel (PLDI 2010). [Safe to the Last Instruction:
  Automated Verification of a Type-Safe Operating System][verve10].
- Edmund B. Nightingale et al. (SOSP 2009). [Helios: Heterogeneous
  Multiprocessing with Satellite Kernels][helios09].
- Microsoft Research [Singularity project page][msr-project] (checked
  2026-12-03) and [CodePlex RDK page][codeplex] (Wayback snapshot,
  2009-12-24).

[osr07]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/osr2007_rethinkingsoftwarestack.pdf
[sealing07]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/EuroSys2007_SealedProcesses.pdf
[singsharp06]: https://www.microsoft.com/en-us/research/wp-content/uploads/2006/04/singsharp.pdf
[spear06]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/eurosys2006_solvingthestartingproblem.pdf
[dpi06]: https://research.cs.wisc.edu/areas/os/Seminar/papers/Deconstructing_Process_Isolation_final.pdf
[tr05]: https://www.microsoft.com/en-us/research/wp-content/uploads/2005/10/tr-2005-135.pdf
[verve10]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/pldi117-yang.pdf
[helios09]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/helios.pdf
[msr-project]: https://www.microsoft.com/en-us/research/project/singularity/
[codeplex]: https://web.archive.org/web/20091224072141id_/http://www.codeplex.com/singularity
