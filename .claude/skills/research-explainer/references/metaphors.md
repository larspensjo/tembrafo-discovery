# Everyday pictures used in the series

Pages at the `lay` and `curious` levels reuse these pictures, so a returning
reader recognises them. Add new ones when a topic needs them, and record
where each picture misleads, so a later page doesn't lean on the wrong part.

| Technical idea | Picture | What it gets right | Where it misleads | First used |
|---|---|---|---|---|
| The computer and its programs | An apartment building; each program is a tenant in its own apartment | Many programs share one machine and need to be kept apart | Real memory is not divided into fixed, equal apartments | Keeping Programs Apart |
| The operating system | The landlord | It hands out space and enforces the house rules | The OS also schedules time, which a landlord doesn't | Keeping Programs Apart |
| Memory | A long row of numbered slots where each program keeps its work | Programs refer to memory by number, and reaching the wrong number is the danger | Hides caches and virtual addresses | Keeping Programs Apart |
| Hardware memory protection (separate address spaces) | Walls between apartments, built into the processor; stepping through a wall takes time | Isolation is enforced by hardware, and crossings (system calls, messages) cost time | Walls suggest physical separation; really each program gets its own view of memory | Keeping Programs Apart |
| Language-based isolation (Singularity) | Programs checked at the door, then sharing one room without walls | Safety comes from checking before running, and crossings get cheaper | Suggests the checker can see everything; it cannot see speculative execution (Spectre) | Keeping Programs Apart |
| Formal verification (seL4) | A computer-checked mathematical proof that the code does what its specification says | Proof covers every possible run, unlike testing | Readers assume "proven" means "secure on any machine"; proofs hold per configuration and under stated assumptions | Keeping Programs Apart |
| Capability hardware (CHERI) | A permission slip attached to every pointer, checked by the processor on each access | Authority travels with the pointer and cannot be forged | Hides revocation, which needs sweeps of memory | Keeping Programs Apart |
| Memory tagging (Arm MTE, Apple EMTE) | Small secret labels on memory, checked on access | Catches many bugs and attacks cheaply | Protection is probabilistic: a guessed or matching label slips through | Keeping Programs Apart |
| Speculative-execution attacks (Spectre) | Tricks that exploit how processors guess ahead, letting code peek at memory in its room | Shows why sharing one room is risky even when every program passed the check | Not a single bug with a single fix | Keeping Programs Apart |
| DMA-capable devices (disk, NIC, GPU) | Delivery robots with a master key that drop packages straight into apartments | Devices write to memory without the processor, so the walls don't stop them | Robots look autonomous; devices act on commands a driver gave them | Keeping Programs Apart |
| IOMMU | A gatekeeper with a list of the apartments each robot may enter | It limits each device to assigned memory | The gatekeeper caches its list; changing it needs explicit invalidation | Keeping Programs Apart |
| IOTLB invalidation and completion wait | Cross the addresses off the list, tell the gatekeeper (and robots that keep their own copy) to forget them, and wait for confirmation | After confirmation, no delivery to those addresses is in flight | Says nothing about a device reusing a queue or address later | Keeping Programs Apart |
