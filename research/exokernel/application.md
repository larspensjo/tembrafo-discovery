# Exokernel Application

The project's initial survey identified Exokernel as a way to give applications
more control over resources. The follow-up discussion proposed studying the
concept on its own, exploring modern adaptations and original ideas, and then
comparing promising combinations. Exokernel remains an architecture candidate,
with evidence so far from [published prototypes](research.md#published-findings-and-limitations).
[Original research seed](../../sources/OS-Research-Seed.md#research-method)

## Candidates for modern evaluation

- **Device queues.** Evaluate whether assigning selected NIC or NVMe queues to
  applications, with IOMMU-backed DMA isolation, gives useful control over
  batching and buffer reuse. Check queue availability, resource accounting, and
  the ability to stop outstanding operations and reclaim buffers. Arrakis's UDP
  results make the fraction of time spent on I/O a useful selection criterion.
  [Direct I/O evidence](research.md#related-research-on-direct-io)
- **Rust interfaces.** Explore whether ownership and explicit state transitions
  can help express buffer lifetimes and the order in which I/O resources are
  released. For revocable memory, distinguish ownership of a handle from current
  access to its backing data. Coordinate revocation with active users and devices
  at runtime. Theseus and RedLeaf are related research leads for language-level
  invariants and isolation.
- **Library compatibility.** Explore a common libOS with conventional interfaces
  alongside optional policies for individual applications. Evaluate how
  libraries with different policies can share data safely and how duplicated
  caches or runtimes affect memory use.

## Levels of resource control

Explore the division of policy and protection for each resource. The system
can enforce ownership, sharing, accounting, and reclamation while delegating
some decisions about how allocated resources are used.
[Exokernel protection mechanisms](research.md#problem-and-mechanism)

| Approach | Who chooses the policy | Potential benefit |
| --- | --- | --- |
| Implicit | The system or a default library | Convenient defaults |
| Declarative | A resource manager uses application hints or constraints | Application knowledge informs global decisions |
| Explicit | The application or its library manages allocated resources | Local decisions can be tailored to the workload |

The approaches could coexist. Shared libraries could offer defaults on top of
explicit controls. Whether Rust interfaces and AI-assisted development make
specialized policies easier to write and verify is a separate hypothesis.

## Reclaimable memory and regeneration cost

Applications could mark reconstructible data as discardable and optionally
estimate the cost of regenerating it. For example, a game engine could describe
the costs of rebuilding cached decoded assets or derived geometry.
The allocator could consider those estimates alongside size, expected reuse,
and system-wide pressure. Fuchsia demonstrates a discard mechanism, and Iyer's
proposal explores regeneration cost in an application-side policy.
[Related research on caching and reclamation](research.md#related-research-on-caching-and-reclamation)

In this candidate, the application declares eligibility in advance and holds
a guard while it uses the data. The allocator can discard eligible backing
storage under pressure. On the next access the application detects invalidation
and rebuilds the data if needed. Advance declaration could let the allocator
reclaim memory without waiting for a user callback. Reclamation latency still
depends on settling active accesses and tearing down any mappings.

Open questions include the granularity of a discardable region, how to express
CPU and I/O regeneration costs, and how to handle stale or inflated estimates.
Compare recovery on explicit access, recovery hidden by a library, and recovery
on a page fault. Check how pinning, concurrent access, and repeated
discard-and-rebuild cycles affect fairness and progress.

## Open questions

- What information does a system-wide allocator need to preserve fairness and
  make good reclaim decisions when applications manage their own caches or
  schedules? How does that change across NUMA nodes? Barrelfish is a related
  research lead for coordination on multicore hardware.
- Which guarantees must hold when a libOS or device fails to return a resource
  promptly? How much latency and complexity do revocation and failure recovery
  add to the normal path?

## Proposed experiments

The [initial replay](../../experiments/cache-replay/README.md) varies admission
with a one-bit hint. Next vary the hint vocabulary and test a recorded build
with application hints available at access time. The [Rust model](../../experiments/revocation/README.md)
checks which revocation errors are caught by the compiler and which depend
on device completion.

- **Policy comparison.** Compare default eviction, manager-directed eviction
  with application hints, and application-selected eviction on the same cache
  traces and budgets. Use a one-pass scan competing with a repeatedly accessed
  working set. Give the hint-based and explicit policies the same knowledge of
  the scan. Include a workload whose reuse fits the default policy and a run
  with stale hints. A trace replay can establish miss counts and bytes fetched.
  A timed run with a shared backing device can show what those misses cost each
  client in throughput and tail latency. Repeat under a shrinking budget.
- **Value of cost estimates.** Hold discard eligibility and the memory budget
  constant. Compare recency-based eviction with a cost-aware policy on data with
  different reconstruction costs. Vary the accuracy of the hints. Measure reclaim
  time, regeneration work, application stalls, and repeated evictions separately.
- **Validity under revocation.** Use a small Rust model to test whether a guard
  can represent valid access through concurrent use, discard, and reconstruction.
  Check which transitions require runtime coordination.
