//! Prepares and checks the microcode file for the boundary probe's loader,
//! with the same parser the probe uses (`ucode.rs`). Build with
//! `.\build.ps1 -Only ucode`.
//!
//!   ucode_tool extract INITRD OUT        the early-cpio AuthenticAMD.bin
//!   ucode_tool check FILE [CPUID] [REV]  what the probe would select;
//!                                        CPUID defaults to 0x00A20F12
//!   ucode_tool corrupt FILE OUT          a copy with one byte of the
//!                                        selected patch flipped, for the
//!                                        loader's refusal test
#[path = "ucode.rs"]
#[allow(dead_code)]
mod ucode;

use std::process::exit;
use ucode::{FileError, Hex, boot_writes, early_cpio_member, find, fits, sha256, verify};

const MEMBER: &str = "kernel/x86/microcode/AuthenticAMD.bin";

fn num(s: Option<&String>, default: u32) -> u32 {
    match s {
        None => default,
        Some(s) => u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or_else(|_| {
            eprintln!("not a hexadecimal number: {}", s);
            exit(2)
        }),
    }
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| {
        eprintln!("{}: {}", path, e);
        exit(2)
    })
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("extract") if a.len() == 4 => {
            let initrd = read(&a[2]);
            let Some(f) = early_cpio_member(&initrd, MEMBER) else {
                eprintln!("{} not found in the early cpio archives of {}", MEMBER, a[2]);
                exit(1)
            };
            std::fs::write(&a[3], f).unwrap();
            println!("{} bytes, sha256 {}", f.len(), Hex(&sha256(f)));
        }
        Some("check") if (3..=5).contains(&a.len()) => {
            let file = read(&a[2]);
            let cpu = num(a.get(3), 0x00A2_0F12);
            println!("file: {} bytes, sha256 {}", file.len(), Hex(&sha256(&file)));
            if !fits(file.len()) {
                println!("refused: {}", FileError::TooLarge);
                exit(1)
            }
            match find(&file, cpu) {
                Err(r) => {
                    println!("refused: {}", r);
                    exit(1)
                }
                Ok(m) => {
                    println!(
                        "patch {:#010x} for cpuid {:#010x}: container at {}, patch at {}, {} bytes, date {:08x}, \
                         proc_rev_id {:#06x}, equivalence entry {:?}",
                        m.id, cpu, m.container, m.offset, m.bytes.len(), m.date, m.proc_rev_id, m.equiv_id
                    );
                    println!("patch sha256 {}", Hex(&m.sha256));
                    if let Err(r) = verify(&m) {
                        println!("refused: {}", r);
                        exit(1)
                    }
                    println!("digest: matches Linux v7.3 amd_shas.c");
                    if a.len() == 5 {
                        let rev = num(a.get(4), 0);
                        let w = if boot_writes(rev, m.id) {
                            "would be written to the boot processor"
                        } else {
                            "would not be written (not newer)"
                        };
                        println!("current revision {:#010x}: {}", rev, w);
                    }
                }
            }
        }
        Some("corrupt") if a.len() == 4 => {
            let mut file = read(&a[2]);
            let at = match find(&file, 0x00A2_0F12) {
                Ok(m) => m.offset + m.bytes.len() / 2,
                Err(r) => {
                    eprintln!("refused: {}", r);
                    exit(1)
                }
            };
            file[at] ^= 0x01;
            std::fs::write(&a[3], &file).unwrap();
            println!("flipped bit 0 of byte {}; file sha256 {}", at, Hex(&sha256(&file)));
        }
        _ => {
            eprintln!("usage: ucode_tool extract INITRD OUT | check FILE [CPUID] [REV] | corrupt FILE OUT");
            exit(2)
        }
    }
}
