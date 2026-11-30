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

The final trace records actual byte ranges requested by Python's ZIP verifier
over an in-memory Git archive of the pinned commit. It has no application
annotations. This checks baseline behavior with a real parser. A captured
build with contemporaneous reuse hints is still needed to compare policies
under realistic contention. Timings for authoring and verification were
untracked. The table reports logical traffic.
