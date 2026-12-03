# What does a one-pass hint buy? (I01, R01)

Run `python experiments/cache-replay/replay.py` from the repository root.
Measured 2026-11-30 with Python 3.13.18 on the [workstation](../../environment.md).
Each client starts cold with four private 4 KiB slots. Each miss fetches one
page. LRU admits every page. The managed policy receives one bit per access
and inserts a one-pass page at lowest priority. The explicit policy receives
the same bit and can bypass admission. Both use LRU for ordinary requests.

| Workload and client | LRU misses | Managed misses | Explicit misses | KiB fetched, same order |
| --- | ---: | ---: | ---: | --- |
| Four index pages plus a scan, application | 160 | 67 | 36 | 640 / 268 / 144 |
| Same accesses, reversed hints, application | 160 | 67 | 160 | 640 / 268 / 640 |
| Interleaved three-page reader, either scan run | 3 | 3 | 3 | 12 / 12 / 12 |
| Four-page working set | 4 | 4 | 4 | 16 / 16 / 16 |
| ZIP integrity check of repository snapshot | 28 | 28 | 28 | 112 / 112 / 112 |

In the scan, admitting even one cold page displaces an index page. One bit
already conveys enough to implement bypass in the manager, so the result
alone gives no reason to delegate eviction. Reversed hints remove the benefit
of bypass. The reader has an independent budget and sees no queue delay in
this model. Its miss count cannot predict foreground latency on a shared disk.
Because each client has a private cache, the reader's count is independent of
the application's hints by construction.

The scan rows sit on a boundary. Each step reads four index pages and one new
scan page, a five-page cycle that four LRU slots cannot hold, so LRU misses on
every access. With reversed hints the managed policy inserts the index pages
at the eviction end, which keeps three of them resident. Its 67 misses come
from that cycle and do not show tolerance of wrong hints. On 2026-12-03 the
script reproduced the table above with Python 3.15.2 on a second Windows 11
machine, then repeated both scan workloads with other budgets:

| Slots | Accurate hints: LRU / managed / explicit | Reversed hints: LRU / managed / explicit |
| ---: | --- | --- |
| 2 | 160 / 160 / 160 | 160 / 129 / 160 |
| 3 | 160 / 160 / 160 | 160 / 98 / 160 |
| 4 | 160 / 67 / 36 | 160 / 67 / 160 |
| 5 | 36 / 36 / 36 | 36 / 36 / 160 |
| 6 | 36 / 36 / 36 | 36 / 36 / 160 |

Accurate hints help only at four slots. With fewer slots the four index pages
cannot all stay resident, and from five slots LRU already keeps them. Below
four slots reversed hints beat accurate ones, because inserting a repeating
set at the eviction end keeps part of it resident. A hit promotes a page
whatever its one-pass bit says, so the model cannot release a page after its
final read. None of these workloads reads a scan page twice.

The final trace records actual byte ranges requested by Python's ZIP verifier
over an in-memory Git archive of the pinned commit. It has no application
annotations. This checks baseline behavior with a real parser. A captured
build with contemporaneous reuse hints is still needed to compare policies
under realistic contention. Timings for authoring and verification were
untracked. The table reports logical traffic.
