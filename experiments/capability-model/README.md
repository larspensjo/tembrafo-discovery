# Capability-layer model (R06, I06, I15)

The [capability-layer step](../../handoff.md#next-step) asks whether
seL4-style integrity and authority confinement hold in a small Rust model of
capability derivation, revocation, untyped memory and device mappings, and
whether the driver containment rules hold under random operation sequences.
Its first work item closes the six gaps the owner's review of 2026-12-04
found in the [containment runtime](../revocation/README.md#containment-extension-i15-r08),
before anything is built on it. Only that item has run so far.

## Item 1: closing the containment gaps

Can each of the six gaps be closed in safe Rust, with a test that fails on the
unfixed runtime and passes on the fixed one?

The revocation experiment's `containment.rs` stays as recorded. Two copies
live here:

- `unfixed.rs` is that file with one change made before any fix: the buffer
  type is a parameter, so that a test can see when the runtime drops a
  buffer. Its ordinary run printed the original's five `ok` lines. It ends
  with the six tests, written against the unfixed API.
- `containment.rs` is the fixed runtime, its ordinary run and the same six
  tests ported to the fixed API. It was revised after the
  [review of 2026-12-05](#review-of-2026-12-05). Neither file uses `unsafe`.

Run from this directory in PowerShell on the [workstation](../../environment.md)
(Ryzen 7 5800X3D, Windows 11 Home build 26300) with rustc 1.99.1
(58cf8f9c3 2026-10-13), default edition, no crates. The session ran the same
rustc and executable commands from Git Bash.

```powershell
New-Item -ItemType Directory -Force build | Out-Null
# Unfixed copy: every gap test fails.
rustc --test unfixed.rs -o build\unfixed_test.exe
if ($LASTEXITCODE -eq 0) { .\build\unfixed_test.exe --test-threads=1 }
rustc --test --cfg gap6 unfixed.rs -o build\unfixed_gap6.exe
# Fixed copy: every gap test passes.
rustc --test containment.rs -o build\containment_test.exe
if ($LASTEXITCODE -eq 0) { .\build\containment_test.exe --test-threads=1 }
rustc containment.rs -o build\containment.exe
if ($LASTEXITCODE -eq 0) { .\build\containment.exe }
rustc --cfg client_frees containment.rs -o build\client_frees.exe
rustc --cfg forge_handle containment.rs -o build\forge_handle.exe
rustc --cfg borrowed_buffer containment.rs -o build\borrowed_buffer.exe
rustc --cfg forged_completion containment.rs -o build\forged_completion.exe
if ($LASTEXITCODE -eq 0) { .\build\forged_completion.exe }
```

The `gap6`, `client_frees`, `forge_handle` and `borrowed_buffer` builds are
expected to fail.

### Results on 2026-12-04

These results are for the version before the review of 2026-12-05. The
[next section](#review-of-2026-12-05) records what the review changed.

On the unfixed copy, all five runnable tests failed, each for the reason its
gap names. The sixth failed to compile. On the fixed copy all six passed.

| Gap | Unfixed copy | Fix in `containment.rs` |
| --- | --- | --- |
| 1. Queues | A completion that queue 1 left in its shared ring retired the command that reused its key after the queue was deleted and re-created. | Submission queues and completion rings are separate, and several queues may share a ring. The runtime reads the ring itself, so no caller supplies an epoch. A ring's epoch advances only when the runtime drains it or a controller reset replaces it. A deleted queue cannot be re-created until its ring's epoch has advanced, and entries it left there retire nothing. A controller reset retires every queue and replaces every ring. |
| 2. Unknown queues | Queue 1 of 1 panicked with an out-of-bounds index in all four entry points: `submit`, `complete`, `queue_reset` and `epoch`. | Every entry point that takes a queue or ring number returns `UnknownQueue` or `UnknownRing`. A ring entry naming a queue that does not complete on that ring retires nothing. |
| 3. Handles | Runtime two read runtime one's handle and discarded through it, which freed runtime two's own region. | A handle carries the issuing runtime's identifier from a process-wide 64-bit counter. Any other runtime refuses it with `ForeignHandle`. |
| 4. Teardown | Ending the run dropped a buffer that was still mapped, with a command outstanding. | `teardown` removes every mapping first, then frees the buffers. It returns the I/O addresses that outstanding commands still name. A runtime dropped without teardown leaks its mapped buffers instead of freeing them. The ordinary run ends with teardown. |
| 5. Address ranges | A two-frame buffer at 0x1000..0x3000 overlapped the next region at 0x2000. | One frame per region: `map` refuses a buffer longer than 4 KiB with `TooLarge`. A larger DMA buffer needs several regions. |
| 6. Payloads | The test did not compile: the reset returns only a count (E0608, cannot index into `usize`). | A write copies its bytes at submission. `delete_queue` and `controller_reset` return each retired command with its region, its direction and, for a write, those bytes, so a retry-safe write can be replayed from a new buffer. |

Each failing test was written before its fix. Porting changed the calls, not
the property the test had failed on. Some assertions exercise operations that
the unfixed copy lacks, so they could not fail there first: the drain,
re-creation and controller-reset checks of gap 1, the `teardown` call of
gap 4, and the replay of gap 6.

The fixed builds:

- **Gap tests.** 6 passed, 0 failed.
- **Ordinary build.** It ran the original scenarios through the new API and
  printed seven `ok` lines, ending with "teardown unmapped 2 regions, then
  freed 2 buffers, 0x3000 quarantined". It exited 0. The only warning is
  the original's, that `mem::forget` of a `Copy` handle does nothing. Two
  scenarios changed with the queue fix. The completion left by deleted
  queue 1 is refused while its ring drains, and the key is reused only
  afterwards. A controller reset discards an unread entry with its ring.
  The original fifth scenario, in which the caller supplied the old epoch,
  has no counterpart, because callers no longer supply one.
- **`client_frees`.** It failed with E0616, as before.
- **`forge_handle`.** It failed with E0451, now on three private fields.
- **`forged_completion`.** It compiled and printed "forged completion
  accepted: address reused". The fixes do not close this open risk. `post`
  stands for anything that can write the completion ring. A failed driver
  with that power can still retire an unfinished command and release its
  I/O address.

`unfixed.rs` has 442 lines and `containment.rs` 650, of which 156 are tests.
Each file needed one build attempt, with no compiler errors in authoring. The
unfixed tests were rebuilt once to remove two warnings from the test code,
and the ordinary run was extended once to remove a warning that
`controller_reset` and `epoch` were used only by tests. One authoring
defect, a call to a method that did not exist, was found by reading before
the first build. Authoring and verification times were untracked. The
author session ran every build.

### Review of 2026-12-05

A review of the item 1 version raised seven findings: four in the runtime,
two in its tests and one missing link from the topic note. Each held when
checked against the code. Before any fix, five new tests ran against a
scratch copy of the 2026-12-04 `containment.rs`, and the old tests ran
against a mutant of that copy. The mutant changed two lines: teardown frees
the buffers before it unmaps them, and `retire` ignores the ring.

| Finding | Version of 2026-12-04 | Fix |
| --- | --- | --- |
| P1. Buffer ownership | The runtime accepted any `B: AsRef<[u8]>`, including a reference to a caller's buffer. After a runtime was dropped without teardown, the caller freed that buffer while its mapping was live: the drop counter read 1, not 0. A buffer stored inline, such as an array, would also move whenever the slot table grew. | `create` takes a `Vec<u8>` and moves its bytes into a heap frame that the runtime owns, so the runtime is no longer generic. The frame's own drop records `Freed` in a per-thread trace, which the tests read. Passing a borrowed buffer fails to compile (`borrowed_buffer`). |
| P2. Request identity | Two writes of the same bytes went to one region. One completed and a reset retired the other. Each result matched both pending requests. | `reap` returns `Done`, and the resets return `Lost`. Each names the queue and the command identifier that `submit` returned. |
| P2. Teardown order | The gap 4 test passed on the mutant whose teardown frees before it unmaps. | Gap 4 maps two regions and checks the trace: both unmaps, then both frees. The ordinary run checks the same order. |
| P2. Ring topology | Ring numbers indexed a table sized by the largest number plus one. Rings 0 and 2 also allocated ring 1. The constructor panicked on the largest `usize` with "attempt to add with overflow". Without overflow checks, the queue would have been left without a ring. | A ring number is a name. The runtime keeps one ring per distinct name, so any number is valid, nothing overflows, and every queue resolves to a ring the runtime holds. |
| P3. Wrong-ring test | The gap 2 test passed on the mutant whose `retire` ignores the ring. Its only wrong-ring entry named a queue that does not exist. | Gap 2 adds two queues on different rings. An entry on the wrong ring retires nothing, and the command then completes on its own ring. |
| P3. Live re-creation | `recreate_queue` on a queue that was never deleted returned success. | It returns `QueueLive`, and the queue's commands stay outstanding. |
| P3. Topic-note link | The [isolation topic note](../../research/isolation/application.md#what-the-model-settles) still listed the six gaps as open. | It links these results and names what is still unverified. |

Results on 2026-12-05, on the same workstation and compiler:

- **Red phase.** On the copy, the six old gap tests passed and the five new
  tests failed, each as the table shows. On its mutant, the six old gap
  tests still passed.
- **Gap tests.** 6 passed, 0 failed. With the same two lines mutated in the
  fixed file, gap 2 failed at its wrong-ring assertion and gap 4 at its
  order assertion. The other four passed.
- **Ordinary build.** It printed the same seven `ok` lines and exited 0. The
  only warning is the `mem::forget` one. The trace now confirms the order
  that the last line reports.
- **`borrowed_buffer`.** It failed with E0308: `create` expects a
  `Vec<u8>` and was given a `&Vec<u8>`.
- **`client_frees` and `forge_handle`.** They failed with E0616 and E0451,
  as before.
- **`forged_completion`.** It still compiles and prints "forged completion
  accepted: address reused".

`containment.rs` now has 790 lines, of which 192 are tests. The review
changes compiled at the first attempt, in nine builds in all. The scratch
copy, its mutant and the five red tests are not kept. The 2026-12-04
version is the one staged in git on 2026-12-05.

### Limits

- The model is still single-threaded, with no interrupts. IOMMU
  invalidation, Delete I/O Submission Queue and controller reset are
  trusted method calls, as before.
- A drain means that the runtime read the ring until it was empty. It
  assumes the NVMe rule that a deleted queue posts nothing once its delete
  has finished (NVMe 2.3, §5.3.4). Deleting and re-creating a single ring
  is not modelled. Only a controller reset replaces rings, and it re-creates
  every queue at once.
- The 4-bit CID generation still wraps after 16 completions on one tag.
  Item 4 of the step is to test that wrap.
- The runtime identifier is checked at run time. A branded-lifetime design
  could make a foreign handle a compile error. It was not tried.
- Leaked buffers stay allocated for the rest of the process. In a kernel
  they would pass to the owner of the device's IOMMU domain. That owner
  must also honour the addresses that teardown leaves quarantined. Neither
  is modelled. Teardown returns no payloads, because it has no reset
  evidence that the commands stopped.
- The copied payloads cost kernel memory per outstanding write, bounded by
  queue depth. The runtime does not decide whether a command is retry-safe.
  The [device evidence](../../research/isolation/device-recovery.md)
  supports replay only for retry-safe NVMe commands.
- The 32-bit epoch and slot-generation counters would panic on overflow in
  a debug build after about 2^32 drains or discards, as the original's
  could.
- A queue and command identifier name a request only until its result
  arrives. The key can then be reused, so a caller must drop its pending
  entry when it reads the result.
- The trace exists only to observe the model. It is kept per thread and
  grows until a test or the ordinary run reads it.
- `forged_completion` stays open, as the
  [containment verdict](../../research/isolation/application.md#driver-containment-and-recovery-i15-r08)
  records.
