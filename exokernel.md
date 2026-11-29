# Exokernel

The project's initial survey identified Exokernel as a way to give applications
more control over resources. The follow-up discussion set the research order:
evaluate the concept on its own, explore modern adaptations and original ideas,
then investigate which combinations are worth pursuing. Exokernel remains an
architecture candidate, with evidence so far from published prototypes.
[Research ideas for operating systems](chatgpt-conversation://6b0b388d-97c8-83eb-9937-a9526b072431) ·
[Exokernel sammanfattning](chatgpt-conversation://6b0c188a-3f08-83eb-877a-45c1902f3c33)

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
  virtual memory and interprocess communication. An application-level stride
  scheduler used directed yields to achieve close to the intended 3:2:1 share
  in a three-process counter workload. Many primitive timings were warm-cache
  microbenchmarks. [Engler et al. (1995), §§4–7][engler95]
- **Xok/ExOS (1997).** On 200 MHz Pentium Pro systems with 64 MB of RAM and
  SCSI disks, common unmodified Unix applications generally performed
  comparably to the FreeBSD and OpenBSD configurations tested. Some I/O
  workloads benefited from the C-FFS library file system. The Cheetah HTTP/1.0
  server, with specialized file-system and TCP code, achieved up to 8× the
  throughput of the fastest Unix HTTP server in the comparison. That result
  combined several optimizations and depended on workload and document size.
  [Kaashoek et al. (1997), §§6–7][kaashoek97]
- **Shared state adds complexity.** Some of ExOS's global tables remained
  writable by other processes. The authors estimated the cost of protecting
  those tables by adding system calls to writes. They also reported difficulty
  designing interfaces that preserve shared invariants, reclaiming memory from
  self-paging libOSes, and making system-wide decisions with limited information
  about how applications use their resources.
  [Kaashoek et al. (1997), §§6.3 and 9.2][kaashoek97]

## Candidates for modern evaluation

- **Device queues.** Evaluate whether assigning selected NIC or NVMe queues to
  applications, with IOMMU-backed DMA isolation, gives useful control over
  batching and buffer reuse. Check queue availability, resource accounting, and
  the ability to stop outstanding operations and reclaim buffers. Arrakis is a
  related research lead for hardware-assisted I/O.
- **Rust interfaces.** Explore whether ownership and explicit state transitions
  can help express buffer lifetimes and the order in which I/O resources are
  released. The protection mechanism still has to enforce revocation across
  processes and devices. Theseus and RedLeaf are related research leads for
  language-level invariants and isolation.
- **Library compatibility.** Explore a common libOS with conventional interfaces
  alongside optional policies for individual applications. Evaluate how
  libraries with different policies can share data safely and how duplicated
  caches or runtimes affect memory use.

## Open questions

- What information does a system-wide allocator need to preserve fairness and
  make good reclaim decisions when applications manage their own caches or
  schedules? How does that change across NUMA nodes? Barrelfish is a related
  research lead for coordination on multicore hardware.
- Which guarantees must hold when a libOS or device fails to return a resource
  promptly? How much latency and complexity do revocation and failure recovery
  add to the normal path?
- Can a small experiment isolate the value of application-specific policy?
  Start with a fixed cache budget and an I/O trace with known locality. Compare
  a general-purpose eviction policy with one that uses application hints, then
  repeat with a competing workload and a shrinking budget. Record the hardware
  and workload, and measure hit rate, throughput, tail latency, and reclaim time.

## Original papers

- Dawson R. Engler, M. Frans Kaashoek, and James O'Toole Jr. (SOSP 1995).
  [Exokernel: An Operating System Architecture for Application-Level Resource
  Management][engler95].
- M. Frans Kaashoek et al. (SOSP 1997).
  [Application Performance and Flexibility on Exokernel Systems][kaashoek97].

[engler95]: https://pdos.csail.mit.edu/6.828/2006/readings/engler95exokernel.pdf
[kaashoek97]: https://pdos.csail.mit.edu/papers/exo-sosp97/exo-sosp97.html
