//! Assembly stubs, exception handling, panic reporting and halting for the hardware probe.
use super::{asm, common, cpuid, Com1, CAPS};
use core::arch::global_asm;
use core::fmt::Write;

// ----------------------------------------------------------------------
// Assembly: system-call entry, interrupt and exception stubs, user code
// ----------------------------------------------------------------------

global_asm!(
    r#"
.text

# ---- Zen 3 mitigation sequences, after Linux v7.3 (R25) ----
#
# FILL_RSB is Linux's __FILL_RETURN_BUFFER(%rax, RSB_CLEAR_LOOPS = 32):
# 32 calls whose return addresses point at INT3 traps, the stack restored
# after each pair, and an LFENCE against a mispredicted loop exit
# (arch/x86/include/asm/nospec-branch.h).
.macro FILL_RSB
mov eax, 16
771:
call 772f
int3
772:
call 773f
int3
773:
add rsp, 16
dec rax
jnz 771b
lfence
.endm

# Linux's write_ibpb (arch/x86/entry/entry.S): IBPB, then the return fill
# that Zen 3 needs because its IBPB leaves return predictions
# (X86_BUG_IBPB_NO_RET). Clobbers rax, rcx and rdx. Linux ends it with
# RET, which under safe RET is a JMP to the return thunk
# (arch/x86/include/asm/linkage.h); so policy A uses
# probe_write_ibpb_thunk, and policy B, which has no thunk,
# probe_write_ibpb.
.p2align 4
.globl probe_write_ibpb
probe_write_ibpb:
mov ecx, 0x49                   # MSR_IA32_PRED_CMD
mov eax, 1                      # PRED_CMD_IBPB
xor edx, edx
wrmsr
FILL_RSB
ret
.p2align 4
.globl probe_write_ibpb_thunk
probe_write_ibpb_thunk:
mov ecx, 0x49
mov eax, 1
xor edx, edx
wrmsr
FILL_RSB
probe_site_t2:
.byte 0xe9
.long 0
int3

# The selector VERW reads, as Linux's x86_verw_sel: the kernel data
# selector, alone in its cache line.
.p2align 6
.globl probe_verw_sel
probe_verw_sel:
.word 0x10
.p2align 6, 0xcc

# Kernel function bodies for the mitigated system calls: a0 ^ a1, as
# call 0. probe_body returns with a plain RET; probe_body_thunk returns
# through the safe-RET return thunk, as every kernel function return does
# under Linux's safe-RET mode. Its JMP is patched at run time
# (probe_hw.rs, `place_srso_alias`), because the thunk's address is chosen
# then.
.p2align 4
.globl probe_body
probe_body:
mov rax, rdi
xor rax, rsi
ret
.p2align 4
.globl probe_body_thunk
probe_body_thunk:
mov rax, rdi
xor rax, rsi
probe_site_t:
.byte 0xe9
.long 0
int3

# A mitigated system call. untrain: call the SRSO untraining sequence on
# entry (a CALL patched at run time); eibpb: write_ibpb on entry; thunk:
# the kernel function returns through the safe-RET thunk; verw: VERW
# before SYSRET (TSA). The order follows Linux's entry_SYSCALL_64.
.macro MSYS untrain, eibpb, thunk, verw, site
push rcx
push r11
.if \untrain
\site:
.byte 0xe8
.long 0
.endif
.if \eibpb
call probe_write_ibpb
.endif
.if \thunk
call probe_body_thunk
.else
call probe_body
.endif
pop r11
pop rcx
mov rsp, qword ptr [rip + probe_user_rsp]
.if \verw
verw word ptr [rip + probe_verw_sel]
.endif
.byte 0x48, 0x0f, 0x07          # sysretq
.endm

# A mitigated thread switch, the same steps as call 2. sibpb: write_ibpb
# before loading the other space's CR3, as Linux's switch_mm does when it
# issues IBPB; with untrain set (policy A) it returns through the thunk.
# Returns its own call number in rax, which thread B passes straight back.
.macro MSW untrain, eibpb, sibpb, verw, site, nr
.if \untrain
\site:
.byte 0xe8
.long 0
.endif
.if \eibpb
push rcx
call probe_write_ibpb
pop rcx
.endif
mov rdx, qword ptr [rip + probe_cur]
lea r8, [rip + probe_thread_rip]
lea r9, [rip + probe_thread_rsp]
lea r10, [rip + probe_thread_regs]
mov qword ptr [r8 + rdx*8], rcx
mov rax, qword ptr [rip + probe_user_rsp]
mov qword ptr [r9 + rdx*8], rax
imul rax, rdx, 48
mov qword ptr [r10 + rax], rbx
mov qword ptr [r10 + rax + 8], rbp
mov qword ptr [r10 + rax + 16], r12
mov qword ptr [r10 + rax + 24], r13
mov qword ptr [r10 + rax + 32], r14
mov qword ptr [r10 + rax + 40], r15
xor rdx, 1
mov qword ptr [rip + probe_cur], rdx
imul rax, rdx, 48
mov rbx, qword ptr [r10 + rax]
mov rbp, qword ptr [r10 + rax + 8]
mov r12, qword ptr [r10 + rax + 16]
mov r13, qword ptr [r10 + rax + 24]
mov r14, qword ptr [r10 + rax + 32]
mov r15, qword ptr [r10 + rax + 40]
lea r10, [rip + probe_thread_cr3]
mov rax, qword ptr [r10 + rdx*8]
test rax, rax
jz 774f
.if \sibpb
push rax
push rdx
.if \untrain
call probe_write_ibpb_thunk
.else
call probe_write_ibpb
.endif
pop rdx
pop rax
.endif
mov cr3, rax
774:
mov rcx, qword ptr [r8 + rdx*8]
mov rsp, qword ptr [r9 + rdx*8]
.if \verw
verw word ptr [rip + probe_verw_sel]
.endif
mov eax, \nr
.byte 0x48, 0x0f, 0x07          # sysretq
.endm

# Calls 4 to 14, reached from the entry through a tree of four bit tests,
# so that every variant, the unmitigated ones included, takes the same
# number of direct branches and no indirect one.
.p2align 4
probe_mit_4:  MSYS 0, 0, 0, 0, probe_nosite_4    # asm path, no mitigation
.p2align 4
probe_mit_5:  MSYS 0, 0, 0, 1, probe_nosite_5    # VERW on exit
.p2align 4
probe_mit_6:  MSYS 1, 0, 1, 0, probe_site_u6     # safe RET
.p2align 4
probe_mit_7:  MSYS 0, 1, 0, 0, probe_nosite_7    # IBPB + fill on entry
.p2align 4
probe_mit_8:  MSYS 1, 0, 1, 1, probe_site_u8     # policy A: safe RET + VERW
.p2align 4
probe_mit_9:  MSYS 0, 1, 0, 1, probe_nosite_9    # policy B: IBPB on entry + VERW
.p2align 4
probe_mit_10: MSW 0, 0, 0, 0, probe_nosite_10, 10  # switch, no mitigation
.p2align 4
probe_mit_11: MSW 1, 0, 1, 1, probe_site_u11, 11   # policy A + IBPB at switch
.p2align 4
probe_mit_12: MSW 0, 1, 0, 1, probe_nosite_12, 12  # policy B
.p2align 4
probe_mit_13: MSW 0, 1, 1, 1, probe_nosite_13, 13  # policy B + IBPB at switch
.p2align 4
probe_mit_14: MSW 0, 0, 1, 0, probe_nosite_14, 14  # IBPB + fill at switch only

# Call sites patched at run time: CALLs to the untraining sequence and the
# body's JMP to the return thunk.
.p2align 3
.globl probe_untrain_sites
probe_untrain_sites:
.quad probe_site_u6, probe_site_u8, probe_site_u11, probe_site_upart
.globl probe_thunk_sites
probe_thunk_sites:
.quad probe_site_t, probe_site_t2

# Ring-0 parts, each one call: probe.rs subtracts the plain call and return.
.p2align 4
.globl probe_part_ret
probe_part_ret:
ret
.p2align 4
.globl probe_part_verw
probe_part_verw:
verw word ptr [rip + probe_verw_sel]
ret
.p2align 4
.globl probe_part_ibpb
probe_part_ibpb:
mov ecx, 0x49
mov eax, 1
xor edx, edx
wrmsr
ret
.p2align 4
.globl probe_part_sbpb
probe_part_sbpb:
mov ecx, 0x49
mov eax, 0x80                   # PRED_CMD_SBPB
xor edx, edx
wrmsr
ret
.p2align 4
.globl probe_part_fill
probe_part_fill:
FILL_RSB
ret
.p2align 4
.globl probe_part_untrain
probe_part_untrain:
probe_site_upart:
.byte 0xe8
.long 0
ret
.p2align 4
.globl probe_part_cpuid
probe_part_cpuid:
push rbx
xor eax, eax
xor ecx, ecx
cpuid
pop rbx
ret

# MSR access that survives a #GP: probe_exc_common resumes a fault at
# probe_rdmsr_insn or probe_wrmsr_insn at probe_msr_fault, which returns 1.
# Only while the probe's interrupt table is loaded.
# probe_rdmsr_safe(msr: edi, out: rsi) -> 0 or 1
.p2align 4
.globl probe_rdmsr_safe
probe_rdmsr_safe:
mov ecx, edi
probe_rdmsr_insn:
rdmsr
shl rdx, 32
or rax, rdx
mov qword ptr [rsi], rax
xor eax, eax
ret
# probe_wrmsr_safe(msr: edi, value: rsi) -> 0 or 1
.p2align 4
.globl probe_wrmsr_safe
probe_wrmsr_safe:
mov ecx, edi
mov eax, esi
mov rdx, rsi
shr rdx, 32
probe_wrmsr_insn:
wrmsr
xor eax, eax
ret
probe_msr_fault:
mov eax, 1
ret

# ---- System-call entry ----
.p2align 4
.globl probe_syscall_entry
probe_syscall_entry:
mov qword ptr [rip + probe_user_rsp], rsp
mov rsp, qword ptr [rip + probe_kstack_top]
cmp rax, 2
je 2f
cmp rax, 3
je 3f
cmp rax, 4
jae 5f
push rcx
push r11
mov rdx, rax
call probe_syscall_dispatch
pop r11
pop rcx
mov rsp, qword ptr [rip + probe_user_rsp]
.byte 0x48, 0x0f, 0x07          # sysretq
2:  # call 2: switch to the other user thread, saving callee-saved registers
mov rdx, qword ptr [rip + probe_cur]
lea r8, [rip + probe_thread_rip]
lea r9, [rip + probe_thread_rsp]
lea r10, [rip + probe_thread_regs]
mov qword ptr [r8 + rdx*8], rcx
mov rax, qword ptr [rip + probe_user_rsp]
mov qword ptr [r9 + rdx*8], rax
imul rax, rdx, 48
mov qword ptr [r10 + rax], rbx
mov qword ptr [r10 + rax + 8], rbp
mov qword ptr [r10 + rax + 16], r12
mov qword ptr [r10 + rax + 24], r13
mov qword ptr [r10 + rax + 32], r14
mov qword ptr [r10 + rax + 40], r15
xor rdx, 1
mov qword ptr [rip + probe_cur], rdx
imul rax, rdx, 48
mov rbx, qword ptr [r10 + rax]
mov rbp, qword ptr [r10 + rax + 8]
mov r12, qword ptr [r10 + rax + 16]
mov r13, qword ptr [r10 + rax + 24]
mov r14, qword ptr [r10 + rax + 32]
mov r15, qword ptr [r10 + rax + 40]
lea r10, [rip + probe_thread_cr3]
mov rax, qword ptr [r10 + rdx*8]
test rax, rax
jz 4f
mov cr3, rax
4:  mov rcx, qword ptr [r8 + rdx*8]
mov rsp, qword ptr [r9 + rdx*8]
mov eax, 2                      # thread B passes the call number back
.byte 0x48, 0x0f, 0x07          # sysretq
5:  # calls 4 to 14: mitigation variants, by a tree on the bits of
    # rax - 4. Each level is one test with a taken branch on either side,
    # so every variant runs four tests and four taken direct branches.
lea r10, [rax - 4]
cmp r10, 10
ja 6f
test r10d, 8
jnz .Ld1
jmp .Ld0
.Ld0:
test r10d, 4
jnz .Ld01
jmp .Ld00
.Ld1:
test r10d, 4
jnz 6f
jmp .Ld10
.Ld00:
test r10d, 2
jnz .Ld001
jmp .Ld000
.Ld01:
test r10d, 2
jnz .Ld011
jmp .Ld010
.Ld10:
test r10d, 2
jnz .Ld101
jmp .Ld100
.Ld000:
test r10d, 1
jnz probe_mit_5
jmp probe_mit_4
.Ld001:
test r10d, 1
jnz probe_mit_7
jmp probe_mit_6
.Ld010:
test r10d, 1
jnz probe_mit_9
jmp probe_mit_8
.Ld011:
test r10d, 1
jnz probe_mit_11
jmp probe_mit_10
.Ld100:
test r10d, 1
jnz probe_mit_13
jmp probe_mit_12
.Ld101:
test r10d, 1
jnz 6f
jmp probe_mit_14
6:
ud2
3:  # call 3: leave user mode, return from probe_enter_user
mov rsp, qword ptr [rip + probe_kernel_rsp]
pop r15
pop r14
pop r13
pop r12
pop rbp
pop rbx
xor eax, eax
ret

# probe_enter_user(mode, n, out, rip, rsp), System V arguments
.p2align 4
.globl probe_enter_user
probe_enter_user:
push rbx
push rbp
push r12
push r13
push r14
push r15
mov qword ptr [rip + probe_kernel_rsp], rsp
mov rsp, r8
mov r11, 2                      # RFLAGS: interrupts stay off
.byte 0x48, 0x0f, 0x07          # sysretq to rcx

.p2align 4
.globl probe_int80
probe_int80:
iretq

.p2align 4
.globl probe_exc_common
probe_exc_common:
# A #GP at one of the two safe MSR instructions resumes at probe_msr_fault.
# Frame: vector, error code, RIP, CS, RFLAGS, RSP, SS.
cmp qword ptr [rsp], 13
jne 53f
push rax
lea rax, [rip + probe_rdmsr_insn]
cmp rax, qword ptr [rsp + 24]
je 51f
lea rax, [rip + probe_wrmsr_insn]
cmp rax, qword ptr [rsp + 24]
jne 52f
51:
lea rax, [rip + probe_msr_fault]
mov qword ptr [rsp + 24], rax
pop rax
add rsp, 16
iretq
52:
pop rax
53:
mov rdi, rsp
and rsp, -16
call probe_exception
ud2

.irp v, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
.p2align 4
probe_exc_\v:
push \v
jmp probe_exc_common
.endr

.p2align 3
.globl probe_exc_table
probe_exc_table:
.irp v, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31
.quad probe_exc_\v
.endr

# User code. Copied into one page and run at USER_BASE, so it must be
# position independent and must not reach outside start..end.
# Entry (thread A): rdi = mode | first call << 8 | second call << 16,
# rsi = samples, rdx = sample buffer. The paired modes alternate the two
# calls, kept at [rsp + 8] and [rsp + 16].
# System call ABI: rax = call, rdi/rsi = arguments; the kernel may
# clobber rax, rcx, rdx, rsi, rdi, r8-r11 and keeps the rest.
.p2align 12
.globl probe_user_start
probe_user_start:
mov r12, rdi
mov r13, rsi
mov r14, rdx
xor r15d, r15d
xor ebp, ebp
sub rsp, 32
mov rax, r12
shr rax, 8
movzx ecx, al
mov qword ptr [rsp + 8], rcx
shr rax, 8
movzx ecx, al
mov qword ptr [rsp + 16], rcx
and r12d, 0xff
20:
cmp r15, r13
jae 29f
lfence
rdtsc
lfence                          # later instructions wait for the start read
shl rdx, 32
or rax, rdx
mov rbx, rax
cmp r12, 1
je 28f
cmp r12, 2
je 22f
cmp r12, 3
je 23f
cmp r12, 4
je 24f
cmp r12, 5
je 25f
cmp r12, 6
je 26f
cmp r12, 7
je 27f
# mode 0: one system call; the two calls alternate
mov eax, dword ptr [rsp + rbp*8 + 8]
mov edi, 5
mov esi, 3
syscall
xor ebp, 1
jmp 28f
22: # mode 2: software interrupt
int 0x80
jmp 28f
23: # mode 3: switch to thread B and back
mov eax, 2
syscall
jmp 28f
24: # mode 4: block of 64 system calls; the call alternates per block
mov qword ptr [rsp], 64
40: mov eax, dword ptr [rsp + rbp*8 + 8]
mov edi, 5
mov esi, 3
syscall
dec qword ptr [rsp]
jnz 40b
xor ebp, 1
jmp 28f
25: # mode 5: block of 64 switch round trips
mov qword ptr [rsp], 64
41: mov eax, 2
syscall
dec qword ptr [rsp]
jnz 41b
jmp 28f
26: # mode 6: empty block of 64
mov qword ptr [rsp], 64
42: dec qword ptr [rsp]
jnz 42b
jmp 28f
27: # mode 7: block of 64 software interrupts
mov qword ptr [rsp], 64
43: int 0x80
dec qword ptr [rsp]
jnz 43b
28: # mode 1 lands here directly
lfence
rdtsc
shl rdx, 32
or rax, rdx
sub rax, rbx
mov dword ptr [r14 + r15*4], eax
inc r15
jmp 20b
29:
mov eax, 3
syscall
ud2
# Thread B: every switch returns its own call number in rax, so B makes
# the same call back.
.globl probe_user_b
probe_user_b:
syscall
jmp probe_user_b
.globl probe_user_end
probe_user_end:
nop
"#
);

#[unsafe(no_mangle)]
extern "sysv64" fn probe_syscall_dispatch(a0: u64, a1: u64, nr: u64) -> u64 {
    let table = unsafe { &*(&raw const CAPS) };
    common::syscall_body(table, nr, a0, a1)
}

#[unsafe(no_mangle)]
extern "sysv64" fn probe_exception(frame: *const u64) -> ! {
    let f = |i: usize| unsafe { frame.add(i).read() };
    let v = f(0);
    let has_err = matches!(v, 8 | 10 | 11 | 12 | 13 | 14 | 17 | 21 | 29 | 30);
    let (err, rip) = if has_err { (f(1), f(2)) } else { (0, f(1)) };
    let cr2: u64;
    unsafe { asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack)) };
    let _ = writeln!(Com1, "\r\nEXCEPTION vector {} error {:#x} rip {:#x} cr2 {:#x}\r", v, err, rip, cr2);
    halt(3)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let _ = writeln!(Com1, "\r\nPANIC: {}\r", info);
    halt(4)
}

pub(super) fn halt(code: u8) -> ! {
    if cpuid(1, 0).2 & (1 << 31) != 0 {
        // QEMU's isa-debug-exit device, present only when configured.
        unsafe { asm!("out dx, al", in("dx") 0xf4u16, in("al") code, options(nomem, nostack)) };
    }
    loop {
        unsafe { asm!("cli; hlt", options(nomem, nostack)) };
    }
}
