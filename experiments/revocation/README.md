# Buffer revocation (I13, R08)

Can Rust express the difference between a live CPU borrow and an outstanding
device request? On the [Windows workstation](../../environment.md) using
rustc 1.99.1, run from this directory in PowerShell:

```powershell
New-Item -ItemType Directory -Force build | Out-Null
rustc model.rs --out-dir build
.\build\model.exe
rustc --cfg invalid_borrow model.rs --out-dir build
rustc --cfg double_completion model.rs --out-dir build
rustc --cfg drop_in_flight model.rs --out-dir build; .\build\model.exe
rustc --cfg wrong_region model.rs --out-dir build; .\build\model.exe
```

The ordinary run exercises two outstanding requests, independent completions,
discard and rebuild. The two negative builds should report E0502 for revoking
while a CPU borrow is live and E0382 for consuming a completion twice.
A device can outlive the CPU borrow, so a trusted completion handler and
runtime count must authorize reuse. A lost completion leaves the region busy.
This single-region, single-owner model assumes correct delivery to that region.
It models neither concurrent interrupts nor proof that hardware stopped after
reset. There is no unsafe Rust. Authoring and verification times were untracked.

The last two builds show what the model does not catch. On 2026-12-03, with
rustc 1.99.1 on a second Windows 11 machine, both compiled without errors and
exited 0. `drop_in_flight` drops a region with a request outstanding, which
would free a buffer the device can still write. `wrong_region` delivers one
region's completion to another, after which `discard` succeeds while that
region's own request is outstanding. Nothing ties a completion to its region
or keeps the buffer alive until completion. Candidate fixes to compare: the
runtime keeps the buffer until the device completes, completions carry their
region's identity, or separate client and allocator handles share the state.
Safe Rust may skip a destructor with `mem::forget`, so no fix can rely on a
token's `Drop` running.
[Rust standard library](https://doc.rust-lang.org/std/mem/fn.forget.html#safety)

## Containment extension (I15, R08)

Can a trusted runtime that records outstanding commands and device mappings
as children of a region, and matches each completion to exactly one
command, close `drop_in_flight` and `wrong_region`? `containment.rs` tests
both [candidate fixes](../../research/isolation/application.md#bearing-on-the-revocation-model)
in safe Rust without `unsafe`. Run from this directory in PowerShell on the
[workstation](../../environment.md) with rustc 1.99.1:

```powershell
New-Item -ItemType Directory -Force build | Out-Null
rustc containment.rs -o build\containment.exe
if ($LASTEXITCODE -eq 0) { .\build\containment.exe }
rustc --cfg client_frees containment.rs -o build\client_frees.exe
rustc --cfg forge_handle containment.rs -o build\forge_handle.exe
rustc --cfg forged_completion containment.rs -o build\forged_completion.exe
if ($LASTEXITCODE -eq 0) { .\build\forged_completion.exe }
```

Each variant builds its own executable, and each run starts only if its own
build succeeded. The `client_frees` and `forge_handle` builds are expected
to fail.

The runtime owns every buffer. Clients and drivers hold `Copy` handles of
slot and generation, so dropping or forgetting a handle frees nothing.
Rules:

- **Frames.** A frame is reclaimed only when no live device mapping reaches
  it. Removing a mapping stands for the AMD IOMMU procedure: clear the
  entry, invalidate, then wait for `COMPLETION_WAIT`, with ATS disabled.
- **Commands.** Each outstanding command is bound at submission to its
  region, the region's generation and its I/O address. New submissions to a
  busy region stay legal.
- **Completions.** A completion is looked up by the queue and command
  identifiers the device reports. Its CID carries a 4-bit generation over
  the tag, as in Linux's NVMe driver, and the runtime checks the epoch of
  the ring it read the completion from. A queue reset retires every command
  on the queue and starts a new epoch.
- **Quarantine.** An I/O address that an outstanding command still names is
  never handed out again until that command is retired.

Results on 2026-12-04, on the workstation:

- **Ordinary build.** It compiled on the first attempt in 0.6 s. rustc
  warned that `mem::forget` of a `Copy` handle does nothing, which is the
  point. The run printed five `ok` lines and exited 0. It checks that
  discard is refused with two commands outstanding, and refuses a duplicate
  completion both before and after its tag is reused. Completions are
  consumed out of order. A completion retires the command bound at
  submission, and a forged key is refused. After a lost completion, the
  frame is released once its mapping is invalidated, while its I/O address
  stays quarantined until the queue resets. A completion read from the old
  ring is refused although the new epoch reused its key. The test supplies
  the old epoch itself.
- **`client_frees`.** It failed with E0616: the runtime's fields are
  private.
- **`forge_handle`.** It failed with E0451: a handle cannot be built outside
  the runtime.
- **`forged_completion`.** It compiled and exited 0. A driver that reads the
  completion ring itself can report a command the device has not finished.
  The frame stays protected, because reclaiming it never depends on a
  completion. The key and the quarantined I/O address become reusable,
  however, so the device may still write through that address into its next
  buffer.

Rerun later on 2026-12-04 with the commands above, after the owner's review
and with the source unchanged: the same four results. The ordinary build
took 0.5 s. `client_frees` and `forge_handle` failed with E0616 and E0451
and wrote no executable. `forged_completion.exe` printed the five `ok`
lines, then "forged completion accepted: address reused", and exited 0.

The two earlier gaps map onto these results:

- **`drop_in_flight`.** Discard now waits for the mapping to be removed,
  not for a destructor or a completion.
- **`wrong_region`.** No call delivers a completion to a region, and a
  completion retires the command recorded at submission. That holds only
  while no older completion carrying the same key can still arrive. The
  CID's 4-bit generation repeats after 16 completions on one tag, so a
  delayed duplicate of the first completion would retire the seventeenth
  command on that tag, possibly another region's, and release its
  quarantined I/O address. The model does not test the wrap.

What remains is the `forged_completion` case. Trusted code must read
completions from a ring that the driver cannot write, either directly or
through device commands that name the ring's addresses. Otherwise address
reuse must not depend on the driver's reports at all. Every address its
commands may name then stays out of use from submission until trusted
reset evidence. Quarantine that starts when a failure is detected is too
late for a command the driver reported falsely before detection.

Limits: single-threaded, with no interrupts. IOMMU invalidation and reset
evidence are trusted method calls, not hardware. The 4-bit counter wraps
after 16 completions on one tag, as in Linux. `submit` binds the I/O
address as if the runtime wrote the device descriptor. Queue memory is not
modelled as regions. Device firmware is trusted, as in the
[threat model](../../decision-log.md#2026-11-30---threat-model-hostile-applications-faulty-drivers).
`containment.rs` has 302 lines and no `unsafe`. One build attempt was
needed and the compiler caught no authoring defects. Authoring and
verification times were untracked. The author session ran every build.

The owner's review of 2026-12-04 traced the source without running it. It
found six further gaps, which the
[capability-layer step](../../handoff.md#next-step) is to close:

- **Queues.** One model queue stands for a submission queue and its
  completion ring together, and the caller supplies the epoch. In NVMe,
  completion entries posted before a Delete I/O Submission Queue completes
  can remain unread in a completion queue that several submission queues
  share (NVMe 2.3, §5.3.4). A controller reset affects all I/O queues, not
  one.
- **Unknown queues.** `submit`, `complete`, `queue_reset` and `epoch` index
  the queue vector before validating the number, so an out-of-range queue
  panics instead of being refused.
- **Handles.** Two runtimes both issue slot 0, generation 0, and each
  accepts the other's handle. The `forge_handle` build checks only a
  struct literal.
- **Teardown.** The ordinary run ends with region `d` mapped and one
  command outstanding. Dropping the runtime then frees the buffer without
  `unmap`. The guarantee holds only while the runtime outlives every
  device mapping.
- **Address ranges.** `map` reserves one 4 KiB address per region whatever
  the buffer's length, so a longer buffer would overlap the next region's
  range.
- **Payloads.** An outstanding command keeps no copy of its data. After
  `discard`, a lost write cannot be replayed.

The six gaps were closed on 2026-12-04 in a copy of this runtime, leaving
the results above reproducible:
[capability model, item 1](../capability-model/README.md#item-1-closing-the-containment-gaps).
