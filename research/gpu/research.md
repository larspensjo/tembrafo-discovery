# Vulkan driver reuse and CPU/GPU scheduling

## What a GeForce driver needs from the OS

Vulkan gives an application a standard way to create resources, submit graphics
or compute work, and learn when it finishes. The loader connects the application
to an installable client driver (ICD). Below that interface, the driver relies
on OS services to manage memory and submit work to the device. Presenting an
image on screen adds a platform-specific surface and swapchain. A compute
dispatch or offscreen render can run before a window system exists.
[Khronos loader and driver interface](https://github.com/KhronosGroup/Vulkan-Loader/blob/main/docs/LoaderDriverInterface.md) ·
[Vulkan window system integration](https://docs.vulkan.org/spec/latest/chapters/VK_KHR_surface/wsi.html)

| Existing stack | What it provides | What reuse requires |
| --- | --- | --- |
| NVIDIA vendor driver | NVIDIA's Vulkan implementation and hardware support. The Linux release exposes kernel-module source for Turing and later GPUs, including the RTX 3070 Ti. | Linux-specific kernel interfaces, matching user-space components and matching GPU System Processor (GSP) firmware. Some kernel code is OS-independent. The Windows package depends on WDDM, including its graphics memory manager and scheduler. [NVIDIA module architecture and supported devices](https://github.com/NVIDIA/open-gpu-kernel-modules) · [Microsoft WDDM architecture](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/windows-vista-and-later-display-driver-model-architecture) |
| Mesa NVK with Nouveau | An open Vulkan implementation and shader compiler for supported NVIDIA hardware. Mesa reports Vulkan 1.4 conformance for supported GPUs and a Linux 6.6 minimum. | A native port must provide the underlying device services. Nouveau creates a GPU address space, maps buffers into it and submits commands with synchronization. Device initialization and recovery also need an owner. [Mesa NVK](https://docs.mesa3d.org/drivers/nvk.html) · [Nouveau driver interface](https://docs.kernel.org/6.7/gpu/driver-uapi.html) |
| Mesa Venus over virtio-gpu | A guest Vulkan driver serializes commands for a renderer on a host that owns the physical GPU. Mesa lists the proprietary NVIDIA Linux driver among the tested hosts. | The guest needs the Venus transport and host-visible memory support. The renderer has driver-specific memory-mapping requirements. Check the GPU, driver, kernel and hypervisor combination. [Mesa Venus requirements](https://docs.mesa3d.org/drivers/venus.html) · [QEMU virtio-gpu backends](https://www.qemu.org/docs/master/system/devices/virtio/virtio-gpu.html) |

## Prior work on placing and sharing computation

**StarPU answers the application-level question.** A program describes tasks,
the buffers they read or write, and the implementations available for each kind
of processor. The runtime schedules ready tasks and can keep intermediate data
on an accelerator. Augonnet et al. compared placement policies on blocked
matrix operations. For small LU factorizations using three CPU workers and a
Quadro FX5800, predicting worker finish times roughly halved execution time
relative to simpler scheduling. With the slower FX4600, greedy placement came
close. The result depends on the workload and relative device speeds.
[StarPU study, §4.2 and Figure 2](https://people.bordeaux.inria.fr/gaupy/ressources/teachings/2021/algo_hpc/articles-2021/starpu.pdf) ·
[StarPU task and data model](https://starpu.gitlabpages.inria.fr/features.html)

**PTask asks what the OS gains by seeing the work.** Rossbach et al. connected
GPU operations in a dataflow graph, letting adjacent stages share buffers and
overlap transfers with computation. On a Core 2 Quad and GTX 580, their
Windows 7 gesture pipeline processed 154 frames/s from an unconstrained input,
versus 138 for a hand-coded GPU pipeline. Both sustained the camera's 30 frames/s.
Their Linux scheduling experiment accounted for GPU time at dispatch boundaries
in cooperating applications. Clients could bypass the prototype, which limited
its ability to enforce fairness. This matters if ordinary Vulkan applications
and OS-scheduled jobs use the same GPU.
[PTask, §§5.2–6.1 and Table 2](https://www.microsoft.com/en-us/research/wp-content/uploads/2011/10/sosp11rossbach.pdf)

Vulkan compute accepts shaders in SPIR-V, a binary intermediate representation
that the driver can compile for the selected device. A Vulkan queue describes
the work it accepts. The mapping from queues to hardware engines is
implementation-defined, so counting queues cannot establish independent
execution or a bound on how long graphics must wait for compute.
[Khronos SPIR-V guide](https://docs.vulkan.org/guide/latest/what_is_spirv.html) ·
[Khronos queue guide](https://docs.vulkan.org/guide/latest/queues.html)

## Local hardware observation

On 2026-11-29 the Windows development machine reported a Ryzen 7 5800X3D and
a discrete GeForce RTX 3070 Ti (PCI vendor `10de`, device `2482`, 8192 MiB).
NVIDIA driver 621.24 advertised Vulkan device API 1.4.357. One queue family
advertised graphics and compute, and another advertised compute without
graphics. These are capability queries. Dispatch cost, overlap with graphics,
and behavior on other operating systems remain unmeasured.

```powershell
nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv
vulkaninfo --summary
vulkaninfo | Select-String -Pattern 'queueCount|queueFlags'
```
