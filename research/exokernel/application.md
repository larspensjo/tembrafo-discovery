# Exokernel Application

The project's initial survey identified Exokernel as a way to give applications
more control over resources. The follow-up discussion proposed studying the
concept on its own, exploring modern adaptations and original ideas, and then
comparing promising combinations. Exokernel remains an architecture candidate,
with evidence so far from [published prototypes](research.md#published-findings-and-limitations).
[Research ideas for operating systems](chatgpt-conversation://6b0b388d-97c8-83eb-9937-a9526b072431) ·
[Exokernel sammanfattning](chatgpt-conversation://6b0c188a-3f08-83eb-877a-45c1902f3c33)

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
