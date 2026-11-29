# GPU candidates for Tembrafo

## Reusing a Vulkan implementation

Standard Vulkan is a candidate application interface. A Tembrafo task API
could sit alongside it. The Vulkan version, required
extensions, driver and display system are open architectural choices.

- **Reuse the stock GeForce driver in a supported OS.** The shortest path to
  a placement experiment is the installed Windows driver. For a Tembrafo guest,
  try a Linux host that owns the card and exposes Vulkan through Venus. A
  guest-side port is still required. If Tembrafo must own the machine at boot,
  another candidate is to assign the card to a Linux driver VM and build a
  client protocol. That adds device assignment, DMA isolation, reset and
  display ownership to the experiment. Passing the card straight to Tembrafo
  would leave Tembrafo responsible for a physical driver.
  [Driver and virtualization evidence](research.md#what-a-geforce-driver-needs-from-the-os)
- **Investigate NVK for native hardware ownership.** Reuse Mesa's Vulkan
  implementation and its NAK shader compiler. Trace one compute dispatch through
  Nouveau, from allocating and mapping a buffer to submission and completion.
  This gives a concrete inventory of the kernel services a port must supply.
  Reusing NVIDIA's Linux binaries directly would instead require reproducing
  their OS and device interfaces and tracking release compatibility.
  [NVK and NVIDIA dependencies](research.md#what-a-geforce-driver-needs-from-the-os)

Test the application-facing milestones independently. First run a stock
headless Vulkan compute sample, then render and verify an offscreen image.
For a desktop, choose a window-system interface and demonstrate a swapchain
presenting through the compositor to a physical output. Running a sample
establishes one working path. Formal conformance applies to a tested
implementation and configuration.
[Vulkan window system integration](https://docs.vulkan.org/spec/latest/chapters/VK_KHR_surface/wsi.html) ·
[Khronos Vulkan conformance registry](https://www.khronos.org/conformance/adopters/conformant-products/vulkan)

## A CPU/GPU task model

An application might parse an image header on the CPU, filter tiles on either
processor, then consume the resulting image on the GPU for display. Ship a CPU
function and a Vulkan SPIR-V compute shader for the filter. Describe its input
and output layout, dependencies, required features and what counts as an
equivalent result. A CPU-only stage has one eligible target. A stage with both
implementations can be placed each time it becomes ready. Independent tiles
could run on both devices if splitting and joining them pays for itself.
[StarPU and PTask findings](research.md#prior-work-on-placing-and-sharing-computation)

A library can first choose the eligible implementation with the earliest
predicted finish, including queue delay, data movement, execution and any wait
before the next consumer can use the result. A GPU-resident input and output
can change that choice even for the same operation and size. The open OS
question is who admits work when a background job and an interactive renderer
compete. A system-wide budget would need an enforcement point shared with
ordinary Vulkan submissions. A Rust buffer handle can track outstanding
work, but reuse after submission also requires completion or confirmed device
recovery.
[PTask prototype limits](research.md#prior-work-on-placing-and-sharing-computation) ·
[Prior work on revocation](../../synthesis.md#resource-validity-under-revocation)

## First experiment

On the development PC, compare equivalent CPU and Vulkan implementations of
an integer image filter on identical tiles. Check output bytes before timing.
Sweep tile sizes with the input and consumer on the CPU. Repeat with a chain
that keeps intermediates on the GPU, then repeat that chain while another
client renders frames. Charge each path for moving data from its actual producer to
its required consumer. Record the CPU implementation and thread count, driver,
warm-up, repetitions, bytes transferred, end-to-end latency and the renderer's
95th-percentile frame time. Record pipeline creation separately from warm runs.

Use the fixed CPU and fixed GPU results to calibrate a placement rule. Compare
it with both fixed policies on a held-out sequence of mixed tile sizes. If a
size threshold works only when the buffers start in one location, include
residency in the policy. If placement helps the filter but disrupts frames,
test admission limits or smaller batches before promising latency guarantees.
This experiment can use the stock driver while native driver ownership remains
open.
