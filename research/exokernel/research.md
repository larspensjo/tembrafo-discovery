# Exokernel Research

This note covers the Exokernel design and its published prototype results.
See the [application note](application.md) for project-specific candidates and
open questions.

## Problem and mechanism

A general-purpose kernel provides abstractions and policies for applications
with different needs. An application may know more about its access patterns
or deadlines than the kernel does. An exokernel separates **resource
protection from resource management**. The kernel allocates and protects
low-level resources such as physical pages and CPU time. Unprivileged library
operating systems (libOSes) build abstractions such as virtual memory and files,
and can choose policies such as caching and scheduling. For example, a storage
engine could use its knowledge of its own data structures to choose a layout and
prefetch policy. A common libOS can provide conventional interfaces.
[Engler et al. (1995), §§2–3][engler95]

The 1995 design uses three mechanisms. **Secure bindings** let the kernel check
authorization when a binding is established and enforce that binding during
use. With **visible revocation**, the libOS can respond to a reclaim request by
choosing which resource to return and how to preserve its state. An **abort
protocol** lets the kernel break bindings and reclaim resources if the libOS
fails to cooperate. A later prototype, Xok, also illustrates protected sharing.
Its XN disk subsystem lets different file systems share one disk while the
kernel enforces access rules for blocks.
[Engler et al. (1995), §3][engler95] · [Kaashoek et al. (1997), §§3–4][kaashoek97]

## Published findings and limitations

- **Aegis/ExOS (1995).** On MIPS-based DECstations, the authors demonstrated
  low-overhead resource primitives and application-level implementations of
  virtual memory (VM) and interprocess communication (IPC). The SOSP paper's
  abstract reports 10–100× for most measured Aegis primitives and 5–40× for
  measured ExOS VM and IPC primitives relative to Ultrix. The March draft gives
  5–50× for the latter range. On the DEC5000/125, ExOS handled a protection trap
  in 4.8 µs versus 161 µs on Ultrix, while removing read protections from 100
  pages took 143 µs on ExOS versus 102 µs on Ultrix. These timings came from
  repeated operations in single-user mode. An application-level stride scheduler
  also achieved close to the intended 3:2:1 share in a three-process counter
  workload. [Engler et al. (1995), abstract and §§4–7][engler95] · [March draft][engler95draft]
- **Xok/ExOS (1997).** On 200 MHz Pentium Pro systems with 64 MB of RAM and
  SCSI disks, common unmodified Unix applications generally performed
  comparably to the FreeBSD and OpenBSD configurations tested. Some I/O
  workloads benefited from the C-FFS library file system. The Cheetah HTTP/1.0
  server, with specialized file-system and TCP code, achieved up to 8× the
  throughput of the fastest Unix HTTP server in the comparison. That result
  combined several optimizations and depended on workload and document size.
  The authors measured Cheetah before integrating XN into those experiments,
  so the 8× comparison leaves the cost of XN's disk protection open.
  [Kaashoek et al. (1997), §§6–7][kaashoek97]
- **Holding the file-system design constant.** In the 11-operation software
  installation workload, Xok/ExOS took 41 s, OpenBSD with C-FFS took 51 s,
  and the reported 19 s gap implies 60 s for stock OpenBSD. With C-FFS on both systems, eight operations
  performed comparably. The authors left the differences on the other three
  unexplained. In a separate comparison, `fork` took under 1 ms on OpenBSD
  and 6 ms on ExOS, where processes could not share page tables.
  [Kaashoek et al. (1997), §§6.1–6.2][kaashoek97]
- **Xok/ExOS under contention.** On the same hardware, Xok/ExOS and FreeBSD
  took roughly comparable time to complete a mix of CPU- and I/O-intensive
  jobs selected for similar performance in isolation. Xok/ExOS completed a
  second mix faster, with the gap widening up to five concurrent jobs. In that
  mix, archive extraction and recursive copying benefited from C-FFS. The
  authors used matching randomized job sequences on both systems.
  [Kaashoek et al. (1997), §8][kaashoek97]
- **Shared state adds complexity.** Some of ExOS's global tables remained
  writable by other processes. The authors estimated the cost of protecting
  those tables by adding system calls to writes. They also reported difficulty
  designing interfaces that preserve shared invariants, reclaiming memory from
  self-paging libOSes, and making system-wide decisions with limited information
  about how applications use their resources.
  [Kaashoek et al. (1997), §§6.3 and 9.2][kaashoek97]
- **Costs of exposing implementation details.** The authors found direct access
  to kernel data structures useful for observing state, but changing a layout
  could require libOS changes. Aegis's user-level page tables also complicated
  progress when an address translation was needed to run a handler. Xok's x86
  hardware handled page-table walks. The team questioned the value of downloading
  interrupt handlers solely to save a kernel crossing on that hardware.
  [Kaashoek et al. (1997), §§9.1–9.3][kaashoek97]

Engler's thesis describes regenerating data as one option for an application
pager on Xok. It also reports that the team repeatedly introduced extensible
interfaces before supplying usable defaults, which led clients to copy and
modify low-level code. [Engler (1999), §§3.1 and 6.3.3][engler99pdf]

## Related research on caching and reclamation

- **Application-controlled file caching (1994).** Cao et al. let the Ultrix
  kernel allocate cache space among processes while applications chose their
  own replacement policies. On a DEC 5000/240 with SCSI disks, selected
  single-application workloads saw up to about 80% fewer block I/Os and 45%
  shorter elapsed time. The gains depended on the workload and cache size. The
  authors also tested mixtures of two to four concurrent applications. In a
  separate two-reader test with a 6.4 MB cache, switching the background reader
  from least- to most-recently-used eviction increased the other reader's time
  from 53 to 75 s despite almost identical block I/O counts (1,172 and 1,170).
  The authors identify contention for the disk as one way a poor local policy
  can affect its neighbor even when the cache allocator protects its share.
  [Cao et al. (1994), §§5–6 and Table 1, Read390][cao94]
- **Application-assisted memory management (2003).** Iyer's thesis proposal
  used a kernel memory-pressure metric to help applications decide whether to
  retain data or discard and later regenerate it. In a prototype Mozilla
  adaptation on image-heavy pages, the browser could shrink its cache under
  pressure. Expected reuse mattered alongside the cost of rebuilding any one
  object. The evaluation mostly used an 800 MHz Athlon with 256 MB of RAM.
  [Iyer (2003), §§2.3 and 4.2][iyer03]
- **Fuchsia discardable memory.** Zircon lets clients lock discardable virtual
  memory objects during use. Under pressure the kernel can discard the contents
  of unlocked objects. A subsequent lock reports whether discard occurred,
  giving the application a chance to regenerate the contents before reuse.
  [Fuchsia memory reclamation documentation][fuchsia-discard]
- **Predictable memory reclamation (2026).** BRUMM accounts for estimated
  mapping teardown time in L4Re. Estimates based on mean component latencies
  exceeded observed teardown times in the reported mapping benchmarks. The
  tests ran mostly on one core of a dual-socket Xeon Platinum 8358 server. The
  timing model was empirical, and controller and allocator cleanup were outside
  the measured path. [Viktor Reusch, Michael Roitzsch and Horst Schirmeier, *BRUMM: A Case for Predictable Memory Reclamation*, ECRTS 2026, §§5–6][brumm26]

## Related research on direct I/O

Arrakis tested how much of a workload had to be in the network stack for direct
I/O to pay off. On Xeon E5-2430 machines with Intel 82599-based 10 GbE, clients
sent 1 KB UDP packets to a saturated echo server. With zero added application
work, the POSIX and native Arrakis interfaces delivered 2.3× and 3.9× the
throughput of tuned Linux 3.8, respectively. At 64 µs of added work per packet,
the advantage disappeared. This comparison varied application work on the same
network path. The storage prototype used an RS3 controller with one hardware
queue and emulated parts of the proposed storage interface.
[Peter et al. (OSDI 2014), §§2–4.1][arrakis14]

## Original Exokernel sources

- Dawson R. Engler, M. Frans Kaashoek, and James O'Toole Jr. (SOSP 1995).
  [Exokernel: An Operating System Architecture for Application-Level Resource
  Management][engler95].
- M. Frans Kaashoek et al. (SOSP 1997).
  [Application Performance and Flexibility on Exokernel Systems][kaashoek97].
- Dawson R. Engler (MIT doctoral thesis, 1999).
  [The Exokernel Operating System Architecture][engler99] · [PDF mirror][engler99pdf].

[engler95]: https://pdos.csail.mit.edu/6.828/2006/readings/engler95exokernel.pdf
[engler95draft]: https://www.cs.utexas.edu/~dahlin/Classes/UGOS/reading/engler95exokernel.pdf
[kaashoek97]: https://pdos.csail.mit.edu/papers/exo-sosp97/exo-sosp97.html
[engler99]: https://dspace.mit.edu/entities/publication/43da0e71-fc36-4b4a-803f-e1e11ef1d701
[engler99pdf]: https://u.cs.biu.ac.il/~wisemay/2os/microkernels/exokernel.pdf
[cao94]: https://www.cs.columbia.edu/~nieh/teaching/e6118_s00/papers/pei_osdi94.pdf
[iyer03]: https://citeseerx.ist.psu.edu/document?doi=c3b57e1b78cd8437fd2649290de84efcc0fa628a&repid=rep1&type=pdf
[fuchsia-discard]: https://fuchsia.dev/fuchsia-src/concepts/memory/memory_reclamation#discardable-vmos
[brumm26]: https://drops.dagstuhl.de/storage/00lipics/lipics-vol375-ecrts2026/html/LIPIcs.ECRTS.2026.15/LIPIcs.ECRTS.2026.15.html
[arrakis14]: https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-peter_simon.pdf
