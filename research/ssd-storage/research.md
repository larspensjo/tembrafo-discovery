# File systems and SSD placement

NAND flash reclaims space by erasing a group of pages at once. If a group
contains both obsolete and live pages, the SSD may have to copy live pages
before erasing it. Mixing frequently replaced build output with a long-lived
asset can therefore make the asset expensive even if nobody changes it.
On a conventional block SSD, the flash translation layer maps logical block
addresses to physical flash. A log-structured file system also cleans its own
segments. Each layer can incur copying. [Bjørling et al., §§1–2][zns] ·
[Lee et al., §§2.4–2.5][f2fs]

| Approach | What the original work demonstrated | Where the result applies |
| --- | --- | --- |
| F2FS, Lee et al., FAST 2015 | The file system appends to multiple logs. In a mixed mail and JPEG-copy experiment, six logs produced more fully invalid segments available for reuse than two logs. | This measured the live blocks per file-system segment. Physical placement still depended on the SSD. In a separate PCIe test F2FS achieved 1.8× ext4 throughput on the small-file, frequent-sync mail workload. The buffered file-server workload performed similarly across file systems on PCIe. On SATA, F2FS achieved 2.5× ext4 throughput for varmail and 2.4× for fileserver. [Paper, §§3.2.2–3.2.3][f2fs] |
| NVMe Flexible Data Placement (FDP), Allison et al., EuroSys 2025 | A host can label block writes for placement into different reclaim units. CacheLib used this to keep two cache structures apart while the SSD handled reclamation. | In the project's published example with a 930 GB cache on a 1.88 TB FDP SSD, the SSD wrote 1.03 bytes to flash per host byte with FDP and 1.22 without it. The same split offers little for CDN workloads that use only one of the two structures. [Paper][fdp] · [CacheLib configuration and results][cachelib] |
| NVMe Zoned Namespaces (ZNS), Bjørling et al., USENIX ATC 2021 | Software writes sequentially within each zone and resets the zone for reuse. A modified RocksDB achieved roughly twice the write throughput and shorter 99.9th-percentile read latency against a block interface on identical physical hardware. | The host had to manage placement and reclaim whole zones. The benchmark used zone-aware software and a device that exposed this interface. [Paper, §§2, 4–5][zns] |

## Publishing related files together

TxFS exposed file transactions by reusing the file system's journal. Hu et al.
ported SQLite and Git and measured equal or better performance on the tested
workloads while providing crash consistency. The applications could express
which changes belonged together. This is an independent reason to study the
file interface, even on a drive that exposes only ordinary block I/O. Full
transactions also require concurrency control, and the journal bounds the
size of a transaction in this prototype. [Hu et al., USENIX ATC 2018][txfs]

[Tembrafo candidates and proposed comparison](application.md)

[f2fs]: https://www.usenix.org/system/files/conference/fast15/fast15-paper-lee.pdf
[fdp]: https://arxiv.org/abs/2503.11665
[cachelib]: https://cachelib.org/docs/Cache_Library_User_Guides/FDP_enabled_Cache/
[zns]: https://www.usenix.org/system/files/atc21-bjorling.pdf
[txfs]: https://www.usenix.org/system/files/conference/atc18/atc18-hu.pdf
