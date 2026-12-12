// file-calib.rs - file-event calibration for the crossing rates (R05, R06).
//
// Question: how many FileIo events of each kind does the kernel trace record
// per known file call? The crossing-rate pricing counts FileIo events as
// requests (FILE_REQUESTS in etw.rs) and Cleanup/Close apart; this program
// makes a known number of calls so that mapping rests on a measurement.
//
// `file-calib drive DIR N` prepares DIR (a scratch folder it creates), copies
// this executable to DIR\bin\fc-<phase>.exe once per phase and runs each copy
// in turn, one process per phase, so that `crossings etw DUMP --root-name
// fc-<phase>.exe` counts each phase on its own. Phase `none` makes no file
// call: the process start and exit baseline that the other phases subtract.
// Every phase prints one line: phase, calls made, elapsed time.
//
// `file-calib PHASE DIR N` runs one phase (what the driver starts).
// `file-calib clean DIR` deletes DIR (only a folder this program prepared:
// it must hold the marker file).
//
// Nothing outside DIR is written. Build: rustc -O --edition 2021 file-calib.rs
// Tests:  rustc --edition 2021 --test file-calib.rs -o file-calib-test.exe
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const MARKER: &str = "file-calib.marker";
const DATA: &str = "data.bin";
const DIR_ENTRIES: usize = 10;
const BLOCK: usize = 4096;
/// Flushes reach the disk, so that phase makes N / FLUSH_DIVISOR calls.
const FLUSH_DIVISOR: u64 = 50;

/// The phases, in the order the driver runs them. `none` comes first and
/// last, so a drift in the start/exit baseline shows.
pub const PHASES: [&str; 10] = ["none", "open-close", "dup-close", "read", "write", "stat", "dirlist", "flush", "create-delete", "none2"];

fn data(dir: &Path) -> PathBuf { dir.join(DATA) }
fn listdir(dir: &Path) -> PathBuf { dir.join("list") }

/// Creates DIR with the marker, a 64 KiB data file and a folder of
/// DIR_ENTRIES small files. Refuses a DIR that exists without the marker.
pub fn prepare(dir: &Path) -> Result<(), String> {
    if dir.exists() && !dir.join(MARKER).exists() {
        return Err(format!("{} exists and was not made by file-calib; refusing", dir.display()));
    }
    fs::create_dir_all(listdir(dir)).map_err(|e| e.to_string())?;
    fs::write(dir.join(MARKER), b"file-calib scratch folder\n").map_err(|e| e.to_string())?;
    fs::write(data(dir), vec![7u8; 16 * BLOCK]).map_err(|e| e.to_string())?;
    for i in 0..DIR_ENTRIES {
        fs::write(listdir(dir).join(format!("f{}.txt", i)), b"x").map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Runs one phase: `n` calls of its kind (n / FLUSH_DIVISOR for flush).
/// Returns the number of calls made. Setup that a phase needs (opening the
/// file once) happens before its loop and is part of what `none` does not
/// subtract: at most a few events, against n in the thousands.
pub fn run_phase(phase: &str, dir: &Path, n: u64) -> Result<u64, String> {
    let e = |x: std::io::Error| x.to_string();
    let path = data(dir);
    let mut buf = vec![0u8; BLOCK];
    match phase {
        "none" | "none2" => Ok(0),
        // CreateFileW + CloseHandle per call.
        "open-close" => {
            for _ in 0..n { drop(File::open(&path).map_err(e)?); }
            Ok(n)
        }
        // DuplicateHandle + CloseHandle of the duplicate; the original stays
        // open, so no duplicate's close is the last handle.
        "dup-close" => {
            let f = File::open(&path).map_err(e)?;
            for _ in 0..n { drop(f.try_clone().map_err(e)?); }
            Ok(n)
        }
        // ReadFile of 4 KiB at offset 0, from the cache.
        "read" => {
            let f = File::open(&path).map_err(e)?;
            for _ in 0..n { f.seek_read(&mut buf, 0).map_err(e)?; }
            Ok(n)
        }
        // WriteFile of 4 KiB at offset 0, no flush.
        "write" => {
            let f = OpenOptions::new().write(true).open(&path).map_err(e)?;
            for _ in 0..n { f.seek_write(&buf, 0).map_err(e)?; }
            Ok(n)
        }
        // std::fs::metadata: opens, queries and closes the file.
        "stat" => {
            for _ in 0..n { fs::metadata(&path).map_err(e)?; }
            Ok(n)
        }
        // std::fs::read_dir over DIR_ENTRIES files, to the end; one call =
        // one whole listing.
        "dirlist" => {
            let d = listdir(dir);
            for _ in 0..n {
                let k = fs::read_dir(&d).map_err(e)?.count();
                if k != DIR_ENTRIES { return Err(format!("listing found {} entries, not {}", k, DIR_ENTRIES)); }
            }
            Ok(n)
        }
        // WriteFile of 4 KiB at offset 0 followed by FlushFileBuffers.
        "flush" => {
            let f = OpenOptions::new().write(true).open(&path).map_err(e)?;
            let m = (n / FLUSH_DIVISOR).max(1);
            for _ in 0..m { f.seek_write(&buf, 0).map_err(e)?; f.sync_data().map_err(e)?; }
            Ok(m)
        }
        // Create a new file, write 1 byte, close, delete it by path.
        "create-delete" => {
            let p = dir.join("new.tmp");
            for _ in 0..n {
                let mut f = File::create(&p).map_err(e)?;
                f.write_all(b"x").map_err(e)?;
                drop(f);
                fs::remove_file(&p).map_err(e)?;
            }
            Ok(n)
        }
        _ => Err(format!("unknown phase {}", phase)),
    }
}

fn drive(dir: &Path, n: u64) -> Result<(), String> {
    prepare(dir)?;
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    for phase in PHASES {
        let exe = bin.join(format!("fc-{}.exe", phase));
        fs::copy(&me, &exe).map_err(|e| e.to_string())?;
    }
    for phase in PHASES {
        let exe = bin.join(format!("fc-{}.exe", phase));
        let st = Command::new(&exe).arg(phase).arg(dir).arg(n.to_string()).status().map_err(|e| e.to_string())?;
        if !st.success() { return Err(format!("phase {} failed: {}", phase, st)); }
    }
    println!("file-calib done: {} phases, n = {}", PHASES.len(), n);
    Ok(())
}

fn clean(dir: &Path) -> Result<(), String> {
    if !dir.join(MARKER).exists() { return Err(format!("{} has no {}; refusing to delete", dir.display(), MARKER)); }
    fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let r = match a.get(1).map(String::as_str) {
        Some("drive") if a.len() == 4 => a[3].parse::<u64>().map_err(|_| "bad N".to_string()).and_then(|n| drive(Path::new(&a[2]), n)),
        Some("clean") if a.len() == 3 => clean(Path::new(&a[2])),
        Some(p) if a.len() == 4 && PHASES.contains(&p) => a[3].parse::<u64>().map_err(|_| "bad N".to_string()).and_then(|n| {
            let t = Instant::now();
            let calls = run_phase(p, Path::new(&a[2]), n)?;
            println!("phase {} calls {} elapsed_ms {:.1}", p, calls, t.elapsed().as_secs_f64() * 1e3);
            Ok(())
        }),
        _ => Err("usage: file-calib drive DIR N | file-calib PHASE DIR N | file-calib clean DIR".to_string()),
    };
    if let Err(m) = r { eprintln!("file-calib: {}", m); std::process::exit(1); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("file-calib-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn every_phase_makes_its_calls_and_leaves_the_folder_as_prepared() {
        let d = scratch("phases");
        prepare(&d).unwrap();
        for p in PHASES {
            let want = match p { "none" | "none2" => 0, "flush" => 2, _ => 100 };
            assert_eq!(run_phase(p, &d, 100).unwrap(), want, "{}", p);
        }
        assert!(!d.join("new.tmp").exists(), "create-delete leaves no file");
        assert_eq!(fs::read_dir(listdir(&d)).unwrap().count(), DIR_ENTRIES);
        clean(&d).unwrap();
        assert!(!d.exists());
    }

    #[test]
    fn prepare_and_clean_refuse_a_folder_without_the_marker() {
        let d = scratch("foreign");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("keep.txt"), b"k").unwrap();
        assert!(prepare(&d).unwrap_err().contains("refusing"));
        assert!(clean(&d).unwrap_err().contains("refusing"));
        assert!(d.join("keep.txt").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn an_unknown_phase_is_an_error() {
        let d = scratch("unknown");
        prepare(&d).unwrap();
        assert!(run_phase("nope", &d, 1).is_err());
        clean(&d).unwrap();
    }
}
