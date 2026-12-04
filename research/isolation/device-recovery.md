# Device quiescence and recovery evidence (I15, R08)

When a driver fails with DMA outstanding, what evidence shows that the device
has stopped using a frame, a queue or an I/O address? This note collects the
published and vendor evidence for the AMD IOMMU and the
[workstation's](../../environment.md) NVMe SSD, Intel I225-V NIC and
RTX 3070 Ti. It also covers virtio, which a driver VM would use. Candidates
and verdicts are in the
[isolation application note](application.md#driver-containment-and-recovery-i15-r08).
Statements marked *inference* are this project's reasoning.

## AMD IOMMU: releasing frames and fencing a device

All citations in this section are to the
[AMD IOMMU specification, rev. 3.05, January 2020][amd-iommu]. Page numbers
are the printed ones.

- **Releasing a frame.** To "reclaim pages formerly made available to
  devices", software marks the entries not present, issues page
  invalidations and then a `COMPLETION_WAIT`. When that finishes, "the IOMMU
  is designed to ensure that there are no transactions in flight anywhere in
  the system fabric that read or write the invalidated pages" (§2.4.1,
  pp. 116–117). An invalidation counts as complete only when read responses
  for matching DMA have returned and already-translated writes have been
  pushed to the host bridge (§2.4.9.2, p. 131).
- **Fencing a whole device.** To tear down a domain, software updates the
  tables, issues `INVALIDATE_DEVTAB_ENTRY` for each device,
  `INVALIDATE_IOMMU_PAGES` for the domain and `INVALIDATE_IOTLB_PAGES` for
  devices with their own IOTLB. "After COMPLETION_WAIT on the previous steps
  the new mapping is guaranteed to be in effect" (§2.4.4 software note,
  pp. 123–124). With the device table entry's `IR` and `IW` bits clear, the
  device's DMA reads and writes are target-aborted (Table 7, p. 65).
  Clearing the entry's `V` bit does the opposite. Transactions are then
  "passed through" untranslated (Table 7, p. 68), so a teardown must keep
  `V` set. A device with `EX` set bypasses translation and access checks in
  the IOMMU exclusion range (Table 7, p. 63).
- **Device-side translation caches (ATS).** "A trusted I/O device with
  IOTLB support" may issue pretranslated addresses, which "are not checked
  by the IOMMU except to validate that the peripheral has the IOTLB enable
  bit set" (§1.1, p. 30). With the entry's `I` bit clear, the IOMMU
  target-aborts ATS requests (Table 7, p. 64) and refuses pretranslated
  transactions (Table 62, pp. 153–154). With `I` set, releasing a frame
  also depends on the device answering IOTLB invalidations. A device reset
  during an invalidation can leave it unanswered, so software must handle
  `IOTLB_INV_TIMEOUT` events (§§2.1.4.13, 2.5.8; pp. 51, 151).
- **Interrupts.** Fixed and arbitrated MSIs pass through the interrupt
  remapping table (§2.2.5, p. 83). While that table changes, setting the
  entry's `IntCtl` to `00b` target-aborts the device's interrupts (§2.2.2.2,
  p. 71). `IntCtl` applies only while the entry's `IV` bit is set. With `IV`
  clear, "all interrupts are forwarded without remapping" (Table 9, p. 68).
  With `IV` set, `IntCtl = 00b` target-aborts "all fixed and arbitrated
  interrupts". LINT0, LINT1, NMI, INIT and ExtInt are target-aborted only
  while their own pass bits are clear. "There is no pass field to control
  SMI requests" (Table 10, p. 69), and the SMI filter that could block them
  is optional (§1.3.10, p. 44). A change to these fields is followed by
  `INVALIDATE_DEVTAB_ENTRY` (§2.2.2.2, p. 71). Interrupt virtualization can
  post remapped interrupts to a guest (§2.2.8).
- **Firmware description.** The ACPI IVRS table reports "the configuration
  and capabilities of each IOMMU" (§5.2, p. 255). Its IVMD blocks carry
  firmware's "memory usage restrictions or requirements", per device or for
  all devices, which system software must apply when it programs the IOMMU
  (§5.2.2.2, p. 273).
- **Not covered.** The specification does not discuss peer-to-peer traffic
  that a PCIe switch could route between devices without reaching the
  IOMMU. Linux's VFIO documentation treats such paths as the reason for
  IOMMU groups. A group is "a set of devices which is isolatable from all
  other devices in the system", and "the minimum granularity that must be
  used to ensure secure user access". A bridge without ACS can allow
  "redirection without reaching the IOMMU", and a multi-function device may
  have "backdoors between functions" ([VFIO][vfio]).
- **Linux's default trades isolation for speed.** On x86, Linux v6.12
  defaults to lazy invalidation, in which "devices may be able to access
  memory for some time after it has been unmapped". Strict mode invalidates
  on unmap, and untrusted devices always use it, with bounce buffers
  ([IOMMU Kconfig][linux-iommu-kconfig]).

## NVMe controller (WD_BLACK SN850)

From the [NVMe Base Specification, rev. 2.3][nvme23]:

- **Completion identity.** "There are no ordering restrictions for
  completions to the host. Each completion queue entry identifies the
  Submission Queue Identifier and Command Identifier of the associated
  command" (§3.1, p. 38). The CID "is assigned by a host when the command is
  submitted", and "the combination of the SQ Identifier and Command
  Identifier uniquely identifies the command that is being completed"
  (§4.2, Figure 98, p. 141). The CID is unique "when combined with the
  Submission Queue identifier" (Figure 91, p. 135).
- **What completion means.** A command is completed when the controller
  "has completed processing the command" and posted its completion queue
  entry (§1.5, p. 7). The only explicit promise of no further host memory
  access found is for immediate aborts (below).
- **Abort is best effort.** "An Abort command may or may not abort the
  command" (§5.2.1, p. 176). After an immediate abort, the controller "shall
  ensure that … there are no effects of that command (e.g., no host memory
  access …)". An immediate abort is prohibited once a data transfer has
  started and not completed (§5.2.1.1, p. 177).
- **Deleting a queue.** After a successful Delete I/O Submission Queue, every
  command submitted to it is explicitly or implicitly completed, and "the
  controller shall not post completion status" for them. The host may then
  deallocate the queue's memory (§5.3.4, pp. 460–461). Before that, "other
  commands previously submitted to the I/O Submission Queue to be deleted
  may be completed with appropriate status (e.g., Successful Completion,
  Command Aborted due to SQ Deletion)" (§5.3.4, p. 460). Those entries go
  to the I/O completion queue, which the deletion leaves in place. That
  queue can be deleted only after all its submission queues (§5.3.3,
  p. 460).
- **Controller Level Reset.** Clearing `CC.EN` starts one. "The controller
  stops processing any outstanding Admin or I/O commands", deletes all I/O
  queues and is "brought to an idle state. When this is complete, the
  CSTS.RDY bit is cleared to `0'" (§3.7.2, p. 120). The spec does not
  state that idle means no further host memory access.
- **Lost controller.** Host retries of outstanding commands that modify
  data "are able to corrupt user data … unless the host determines that no
  further controller processing of the original commands is possible"
  (§9.6, p. 743). The specification sorts outstanding commands into three
  retry classes (§9.6.3, pp. 746–747). Unrestricted Retry covers idempotent
  commands that change no user data, such as a read. Delayed Retry covers
  idempotent commands that do, such as a write, whose retry "is required to
  be delayed until no further controller processing is possible". Other
  commands are State-Dependent Retry, and their recovery depends "on the
  extent, if any, to which that outstanding command has been processed".
  Idempotence is defined for resubmission "with no intervening commands"
  (§9.6.3.1).

From the [NVMe over PCIe Transport Specification, rev. 1.3][nvme-pcie13]:

- **Function Level Reset.** "NVM Express controllers shall support Function
  Level Reset" (§3.8.5.3, Figure 50, p. 26). An FLR initiates a Controller
  Level Reset (§3.3, p. 11).

Linux v6.12's NVMe driver shows the deployed practice:

- **Generation bits in the CID.** The CID is a 4-bit generation over a
  12-bit tag. A completion whose generation does not match the request is
  refused with "genctr mismatch". The counter advances on completion, and a
  quirk turns it off for controllers that limit CID values
  ([nvme.h][linux-nvme-h], `nvme_cid`, `nvme_find_rq`).
- **Timeout path.** On a timeout, the driver aborts the command once. If
  the command times out again, or is on the admin queue, it disables the
  controller and resets it ([pci.c][linux-nvme-pci], `nvme_timeout`).
- **Disable sequence.** Disabling freezes and quiesces the queues, deletes
  the I/O queues and disables the controller, unless the controller is
  already dead (`CSTS.CFS` set or `CSTS.RDY` clear). It then clears bus
  mastering and cancels the outstanding requests (`nvme_dev_disable`,
  `nvme_pci_ctrl_is_dead`).

## Intel I225-V

This session found no public I225 datasheet. The I225-V
[specifications page][i225v] refers to a datasheet but links only a
product brief (checked 2026-12-04). Intel's support staff state that the
I225/I226 Device Control register details "are available in the Software
User Manual", shared only through Intel Premier Support on a business
justification ([forum answer of 2025-03-26][intel-sum]). The datasheet,
document 596659, "is available in the Intel Resource and Documentation
Center (RDC) and requires premium access" ([forum answer of
2026-02-04][intel-ds]). The register-level evidence below comes from
Intel's Linux `igc` driver at v6.12, which shows the driver's behavior, not
the hardware contract.

- **Device-wide quiescence.** `igc_disable_pcie_master` sets
  `CTRL.GIO_MASTER_DISABLE` and polls until `STATUS.GIO_MASTER_ENABLE`
  clears. Its comment reads "Disables PCI-Express master access and verifies
  there are no pending requests" ([igc_mac.c][linux-igc-mac], line 21). The
  reset path calls it, but on failure only logs "PCI-E Master disable polling
  has failed" before issuing `CTRL.RST` ([igc_base.c][linux-igc-base],
  `igc_reset_hw_base`).
- **Per-queue disable.** `igc_disable_rx_ring_hw` and
  `igc_disable_tx_ring_hw` clear the queue-enable bit and set `SWFLUSH` in
  a single write. They do not poll. `igc_disable_rx_ring` and
  `igc_disable_tx_ring` then clean the ring at once
  ([igc_main.c][linux-igc-main], lines 319 and 7580–7613).
- **Function Level Reset in Linux.** `pcie_flr` waits for the
  Transactions Pending bit, then resets "anyway" if the wait times out. Its
  comment cites PCIe r4.0 §6.6.2: "a device must complete an FLR within
  100ms, but may silently discard requests while the FLR is in progress".
  Linux's reset-method probe offers FLR only when Device Capabilities
  advertises it ([pci.c][linux-pci], `pcie_flr`, `pcie_reset_flr`). The PCIe
  specification itself was not read.

## GeForce RTX 3070 Ti

No public document states when an Ampere GPU's queued work stops accessing
memory. NVIDIA's open kernel modules depend on matching GSP firmware
([GPU driver inventory](../gpu/research.md#what-a-geforce-driver-needs-from-the-os)).
The available evidence describes whole-device recovery:

- **NVIDIA's reset tool.** `nvidia-smi -r` can "clear GPU HW and SW state",
  requires that no application uses the device, and "is not guaranteed to
  work in all cases. It is not recommended for production environments at
  this time". "On Windows, GPU reset is implemented as a driver restart."
  The option lists no product classes, and GeForce support beyond the Titan
  series has "very limited information" ([nvidia-smi][nvidia-smi]).
- **Windows recovery.** Windows detects a hang after two seconds by
  default. The driver "must stop accessing memory and shouldn't access
  hardware", then resets the GPU. The video memory manager "purges all
  allocations from video memory", and applications "must release and then
  re-create" their devices. By default, the next hang after five hangs and
  recoveries within one minute bug-checks the machine
  ([TDR][ms-tdr], updated 2025-11-07). Since WDDM 1.2, TDR "allows parts of
  individual physical adapters to be reset, instead of requiring an
  adapter-wide reset", if the driver supports per-engine reset. The
  scheduler puts the device that owned an aborted packet into an error
  state. It escalates to an adapter-wide reset when an engine reset fails or
  affects a paging packet, and "all devices that own allocations referenced
  by that paging packet are put in the error state as well"
  ([TDR changes in Windows 8][ms-tdr8]). *Inference:* other applications'
  devices survive an engine reset that does not escalate.
- **Vulkan's model.** "It is not possible to reset the logical device to a
  non-lost state", but "the lost state is specific to a logical device
  (VkDevice), and the corresponding physical device (VkPhysicalDevice) may
  be otherwise unaffected". "In some cases, the physical device may also be
  lost" ([Lost Device][vk-lost]).

## Virtio, the interface of a driver VM

From [virtio 1.3 CSD01][virtio13]:

- **Completion identity.** In a split virtqueue, a used-ring entry's `id`
  "indicates the head entry of the descriptor chain describing the buffer",
  and "len the total of bytes written into the buffer" (§2.7.8). A packed
  virtqueue returns the Buffer ID instead (§2.8). Devices need not use
  buffers in order unless they offer `VIRTIO_F_IN_ORDER` (§2.6). If it is
  negotiated, one used entry can stand for a whole batch: "The skipped
  buffers (for which no used ring entry was written) are assumed to have
  been used (read or written) by the device completely" (§2.7.9, and
  §2.8.8 for packed queues).
- **Reset contract.** "A device MUST NOT send notifications or interact with
  the queues after indicating completion of the reset by reinitializing
  device status to 0" (§2.4.1). Over PCI, the driver must wait to read 0
  before reinitializing (§4.1.4.3.2). A single queue can be reset with
  `VIRTIO_F_RING_RESET` (§2.6.1.1.1).
- **Done with a buffer.** The used ring "is where the device returns buffers
  once it is done with them" (§2.7.8). A text search found no normative
  requirement that forbids a device to access a buffer after marking it
  used. *Inference:* a faulty backend can break that description, so a
  used entry is evidence only from a working device.

## Workstation observation, 2026-12-04

Windows device properties on the
[workstation](../../environment.md#pci-topology-and-dma-isolation) show the
NVMe SSD and the GPU on separate CPU root ports. The I225-V sits behind the
B550 chipset with a USB and a SATA controller. The GPU's second function is
its HD Audio controller. Windows reported no ATS, ACS or FLR properties for
any PCI device, so those capabilities remain unobserved. For the NVMe SSD,
the transport specification requires FLR support, but whether this
controller completes an FLR when it has failed is a separate question.

## Sources

- AMD. [AMD I/O Virtualization Technology (IOMMU) Specification, 48882
  rev. 3.05][amd-iommu], January 2020. AMD's site refuses automated
  downloads, so the owner supplied a local copy, read on 2026-12-04.
- NVM Express. [NVM Express Base Specification, rev. 2.3][nvme23], ratified
  2025-08-01.
- NVM Express. [NVMe over PCIe Transport Specification, rev. 1.3][nvme-pcie13],
  ratified 2025-08-01, read 2026-12-04.
- OASIS. [Virtual I/O Device (VIRTIO) Version 1.3, CSD01][virtio13],
  2023-10-06.
- Linux source and documentation at tag v6.12: [VFIO][vfio], [IOMMU
  Kconfig][linux-iommu-kconfig], [nvme.h][linux-nvme-h], [NVMe PCI
  driver][linux-nvme-pci], [igc_mac.c][linux-igc-mac],
  [igc_base.c][linux-igc-base], [igc_main.c][linux-igc-main], [PCI
  core][linux-pci].
- Vendor documentation, read 2026-12-04: NVIDIA
  [nvidia-smi][nvidia-smi] (no date shown), Microsoft
  [TDR][ms-tdr] and [TDR changes in Windows 8][ms-tdr8], Khronos
  [Vulkan Devices and Queues][vk-lost] (latest), Intel
  [I225-V specifications][i225v]. Intel Community answers by Intel support
  staff on the [Software User Manual][intel-sum] and the
  [datasheet][intel-ds], read 2026-12-04.

[amd-iommu]: https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/specifications/48882_IOMMU.pdf
[nvme23]: https://nvmexpress.org/wp-content/uploads/NVM-Express-Base-Specification-Revision-2.3-2025.08.01-Ratified.pdf
[nvme-pcie13]: https://nvmexpress.org/wp-content/uploads/NVM-Express-NVMe-over-PCIe-Transport-Specification-Revision-1.3-2025.08.01-Ratified.pdf
[vfio]: https://github.com/torvalds/linux/blob/v6.12/Documentation/driver-api/vfio.rst
[linux-iommu-kconfig]: https://github.com/torvalds/linux/blob/v6.12/drivers/iommu/Kconfig#L98-L133
[linux-nvme-h]: https://github.com/torvalds/linux/blob/v6.12/drivers/nvme/host/nvme.h#L570-L612
[linux-nvme-pci]: https://github.com/torvalds/linux/blob/v6.12/drivers/nvme/host/pci.c#L1316
[linux-igc-mac]: https://github.com/torvalds/linux/blob/v6.12/drivers/net/ethernet/intel/igc/igc_mac.c#L21
[linux-igc-base]: https://github.com/torvalds/linux/blob/v6.12/drivers/net/ethernet/intel/igc/igc_base.c#L19
[linux-igc-main]: https://github.com/torvalds/linux/blob/v6.12/drivers/net/ethernet/intel/igc/igc_main.c#L7580-L7613
[linux-pci]: https://github.com/torvalds/linux/blob/v6.12/drivers/pci/pci.c#L4541-L4581
[i225v]: https://www.intel.com/content/www/us/en/products/sku/184676/intel-ethernet-controller-i225v/specifications.html
[intel-sum]: https://community.intel.com/t/linux-diriver-defines-of-device-control-register-of-i225-i226/131028/10
[intel-ds]: https://community.intel.com/t/i225-i226-datasheet-and-reference/136915/2
[nvidia-smi]: https://docs.nvidia.com/deploy/nvidia-smi/index.html
[ms-tdr]: https://learn.microsoft.com/en-us/windows-hardware/drivers/display/timeout-detection-and-recovery
[ms-tdr8]: https://learn.microsoft.com/en-us/windows-hardware/drivers/display/tdr-changes-in-windows-8
[vk-lost]: https://docs.vulkan.org/spec/latest/chapters/devsandqueues.html
[virtio13]: https://docs.oasis-open.org/virtio/virtio/v1.3/csd01/virtio-v1.3-csd01.html
