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

## Tagged Rust slice functions

The owner's proposal is to write one elementwise operation in Rust and call
it on an ordinary slice. The application runtime would choose the CPU or GPU
on each call. The proposed attribute marks the loop in this example.

```rust
#[compute_shader(elementwise)]
fn threshold(pixels: &mut [u32]) {
    for pixel in pixels {
        *pixel = if *pixel >= 128 { 255 } else { 0 };
    }
}

let mut pixels = [12, 128, 200];
threshold(&mut pixels);
assert_eq!(pixels, [0, 255, 255]);
```

A prototype could check the syntax of one `for x in slice` loop over a
single `&mut [u32]` parameter. Allow assignments to `*x` built from its
current value, integer literals, comparisons, bitwise operations, shifts by
literal counts below 32, and `if` expressions. Calls, indexing and references
to other state fall outside this grammar. Each iteration then touches only
its own element, a property the attribute macro can check from tokens.
[Rust procedural macro interface](https://doc.rust-lang.org/reference/procedural-macros.html)

Generate a shared Rust element function and two callers. The CPU caller runs
an optimized sequential loop. The GPU entry point handles one index and
checks it against the slice length. A separate build step runs Rust GPU's
`spirv-builder` on the generated device crate and embeds the resulting SPIR-V
in the application. For an empty slice the wrapper returns immediately.
Otherwise it consults the calibrated rule below, using the CPU if the GPU or
its calibration is unavailable. It can reuse a Vulkan pipeline across calls.
[Rust kernel and placement precedents](research.md#rust-kernels-and-automatic-device-selection)

For I09, the shipped SPIR-V can run on devices that support its required
features. The driver compiles it for the card when creating the pipeline.
Test build reproducibility by comparing module hashes from two clean builds
with pinned tools. After a driver update, check pipeline cache compatibility,
rebuild incompatible caches and compare GPU output with the CPU reference.
Identical SPIR-V can yield different device code across driver versions.
[Vulkan pipeline cache format and compatibility](https://docs.vulkan.org/spec/latest/chapters/pipelines.html#pipelines-cache-header)

Both paths must produce identical bytes and finish using the borrowed slice
before returning. On the discrete GPU, a prototype could stage the input,
wait for completion and copy the result back on success. Keeping the caller's
original bytes until then would also permit a CPU retry after device failure.
Two ordinary calls give the caller a chance to change the pixels between
them. A chain that keeps intermediate results on the GPU needs a scope or
buffer whose ownership spans the stages.

## First experiment

On the Ryzen 7 5800X3D and RTX 3070 Ti, test the threshold above and a
fixed sequence of XORs and shifts with more work per element. Use one
`u32` per sample to avoid requiring 8-bit storage-buffer support. This moves
four times as many bytes per transfer as packed 8-bit grayscale, so report
the crossover for this representation. Check both paths against identical
expected bytes, including an empty slice and a length one past a workgroup
boundary. [Vulkan storage widths](https://docs.vulkan.org/guide/latest/extensions/shader_features.html)

Calibrate once offline. Sweep tile lengths on the single-threaded release
CPU loop and the forced Vulkan path. For each filter and producer/consumer
pair, fit the length cutoff that minimizes total completion time, also
allowing an always-CPU or always-GPU choice. Freeze the rule for that
hardware and driver. On a held-out mix of lengths, compare automatic
selection with both fixed paths, including the runtime lookup in the timing.

Charge each path for moving data from its actual producer to its required
consumer. The two cases have different timing boundaries.

- For a host slice, time from function entry until the caller can read the
  result. Include uploads, queue delay, execution, synchronization and readback.
- For a GPU-produced image, time from the producer's completion until a
  dependent render pass has consumed the filtered buffer. Charge the slice
  path for bringing the input to the host and returning the result to the
  renderer. Its wrapper sees host slices at each call. Compare the same
  filters in a task graph that knows the endpoints and can retain GPU
  intermediates. Read back the output for verification outside this interval.

Repeat with a competing renderer. Record thread count, driver, warm-up,
repetitions, bytes transferred, end-to-end latency and the renderer's
95th-percentile frame time. Report pipeline creation separately from warm
runs. If placement improves compute latency but disrupts frames, try smaller
batches or admission limits on the stock driver.
