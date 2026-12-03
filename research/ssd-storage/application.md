# Storage candidates for Tembrafo

## Place writes by expected lifetime

Start with ordinary NVMe block I/O. The Windows system drive on the project PC
reported model `WDS100T1X0E-00AFY0` on the NVMe bus, which matches the 1 TB
WD_BLACK SN850. This identifies a baseline for a later timed comparison.
FDP and ZNS are optional experiments for hardware that advertises them.
[Manufacturer's data sheet](https://documents.sandisk.com/content/dam/asset-library/en_us/assets/public/western-digital/product/internal-drives/wd-black-ssd/data-sheet-wd-black-sn850-nvme-ssd.pdf)

A build tool knows that a group of intermediate files will disappear together
at the end of a build. It could attach that information to its writes. The
file system could append them to the same segments, while placing installed
assets elsewhere. After the build tool deletes the intermediates, the cleaner
could reclaim whole segments with little copying. Applications that supply no
hint get a system-selected layout. A wrong prediction may cost space or
performance. The cleaner must preserve every block still referenced by live
files or snapshots, even after its predicted lifetime has passed.
[F2FS and FDP evidence](research.md)

### First experiment

1. Replay one deterministic trace against a small segment allocator. Interleave
   writes of retained assets and build intermediates, then delete the latter
   by build. Compare one shared log, grouping by observed update history,
   and grouping by the build tool's predicted lifetime. Use the same capacity,
   free-space reserve, segment size, cleaning rule, and logical operations.
2. Run long enough to trigger repeated cleaning at moderate and high occupancy.
   Add a workload with uniform lifetimes and one with misleading hints. Record
   live bytes copied during cleaning per application byte written, free space
   tied up in partially filled segments, and foreground cleaning events.
   Repeat with a captured build lifecycle including writes and deletions. Use only
   lifetime information available to the tool at write time.
3. If hints save copying beyond what history predicts, test whether that
   affects users. Compare with ext4 and F2FS on an expendable test volume.
   Time foreground reads and durable saves during a background build. Match
   durability, cache budgets, and offered load. Record throughput, p99 latency,
   drive model and firmware, fill level, warm-up, and repetitions. Count host
   writes separately. Device write amplification requires a physical media-write
   counter as well as a host-write counter. Record whether deletions send
   discard (TRIM, NVMe Deallocate) to the drive. Without it the drive still
   treats deleted blocks as live and may copy them during its own garbage
   collection, which confounds the comparison. ext4 sends discards only with
   the `discard` mount option.
   [ext4 mount options](https://docs.kernel.org/admin-guide/ext4.html#options)
   Intermediates deleted before writeback never reach the drive, so report
   host bytes written per application byte. Check that bypassing cache
   admission (I01) does not turn such in-memory handoffs into SSD reads.

Favor automatic grouping if hints add little or strand too much space.
A benefit confined to file-system cleaning would still be meaningful on a
block SSD. A claim about reduced NAND writes needs device measurements.

## Publish related files atomically

A package installer could stage a new binary and its manifest, then publish
both with one durable commit. After a crash the files must agree on the
version, and an acknowledged commit must survive. Compare this with staging a
versioned directory, syncing its files and directories, then atomically
switching and syncing a reference to it. Inject crashes at persistence
boundaries and measure commit latency and recovery time. The outcome informs
transactional state (I08) whether Tembrafo ultimately names data by paths or
by persistent object IDs (I05). [TxFS findings](research.md#publishing-related-files-together)
