use super::{fixture_lines, fixture_with, CounterWindow};
use crate::etw;

// Assumed xperf text layouts, to be checked against the first 30 s dump.
// Some columns deliberately move away from the order used by other events.
const PROFILE: &str = "BeginHeader
P-Start,TimeStamp,Process Name ( PID),ParentPID
P-End,TimeStamp,Process Name ( PID)
SampledProfile,TimeStamp,ThreadID,InstructionPointer,Process Name ( PID)
Stack,TimeStamp,ThreadID,Address
ImageLoad,TimeStamp,Process Name ( PID),ImageBase,ImageSize,FileName
EndHeader
P-Start,1,root.exe (10),99
P-Start,2,child.exe (11),10
P-Start,3,msmpeng.exe (20),4
ImageLoad,4,System (4),0xffff800000000000,0x1000,C:\\Windows\\ntoskrnl.exe
ImageLoad,5,System (4),0xffff800000001000,0x1000,filter.sys
ImageLoad,6,child.exe (11),0x1000,0x1000,C:\\build\\child.exe
SampledProfile,10,7,0xffff800000000000,child.exe (11)
Stack,10,7,0xffff800000000000
Stack,10,7,0xffff800000000001
Stack,10,7,0xffff800000001000
Stack,10,7,0x1000
Stack,10,77,0x1000
SampledProfile,11,7,0x00007fffffffffff,child.exe (11)
SampledProfile,12,8,0x1000,msmpeng.exe (20)
SampledProfile,13,9,0xffff800000000010,System (4)
SampledProfile,14,0,0xffff800000000020,Idle (0)
P-End,15,root.exe (10)
P-End,16,msmpeng.exe (20)
P-Start,17,other.exe (20),4
SampledProfile,18,8,0x1000,other.exe (20)
SampledProfile,19,7,0xffff800000001000,child.exe (11)
Stack,19,7,0xffff800000001001
";

fn has(lines: &[String], want: &str) {
    assert!(lines.iter().any(|line| line == want), "missing {want:?} in {lines:#?}");
}

#[test]
fn samples_split_by_address_and_process_instance() {
    let lines = fixture_lines(PROFILE, true, false, None);
    for (class, kernel, user) in [("whole machine", 4, 3), ("tree", 2, 1),
        ("MsMpEng.exe", 0, 1), ("System", 1, 0), ("Idle", 1, 0), ("rest", 0, 1)] {
        has(&lines, &format!("SampledProfile {class}: {kernel} kernel, {user} user"));
    }
}

#[test]
fn exclusive_modules_count_only_the_sample_ip() {
    let lines = fixture_lines(PROFILE, true, false, None);
    has(&lines, "tree kernel IP (exclusive) ntoskrnl.exe: 1 (50.0 %)");
    has(&lines, "tree kernel IP (exclusive) filter.sys: 1 (50.0 %)");
}

#[test]
fn inclusive_modules_count_once_per_sample() {
    let lines = fixture_lines(PROFILE, true, false, None);
    has(&lines, "tree inclusive module denominators: 2 samples with a stack, 2 kernel samples with a stack");
    has(&lines, "tree kernel stack module (inclusive) ntoskrnl.exe: 1 (50.0 %)");
    has(&lines, "tree kernel stack module (inclusive) filter.sys: 2 (100.0 %)");
    has(&lines, "tree kernel stack module in kernel samples (inclusive) filter.sys: 2 (100.0 %)");
    has(&lines, "tree user stack module (inclusive) child.exe: 1 (50.0 %)");
}

#[test]
fn inclusive_denominators_exclude_stackless_samples_and_keep_execution_mode() {
    let dump = PROFILE.replace("SampledProfile,11,7,0x00007fffffffffff,child.exe (11)",
        "SampledProfile,11,7,0xffff800000000031,child.exe (11)\n\
         SampledProfile,11,8,0x1000,child.exe (11)\nStack,11,8,0x1000");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "tree inclusive module denominators: 3 samples with a stack, 2 kernel samples with a stack");
    has(&lines, "tree kernel stack module (inclusive) filter.sys: 2 (66.7 %)");
    has(&lines, "tree kernel stack module in kernel samples (inclusive) filter.sys: 2 (100.0 %)");
}

#[test]
fn inclusive_modules_include_the_ip_when_frames_omit_it() {
    let dump = PROFILE.replace("Stack,10,7,0xffff800000000000\nStack,10,7,0xffff800000000001\n", "");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "tree kernel stack module (inclusive) ntoskrnl.exe: 1 (50.0 %)");
    has(&lines, "tree kernel stack module in kernel samples (inclusive) ntoskrnl.exe: 1 (50.0 %)");
}

#[test]
fn reports_samples_without_stacks_and_unattached_frames() {
    let lines = fixture_lines(PROFILE, true, false, None);
    has(&lines, "SampledProfile tree: 1 samples without a stack");
    has(&lines, "SampledProfile whole machine: 5 samples without a stack");
    has(&lines, "Stack whole machine: 1 unattached frame rows");
}

#[test]
fn headline_discloses_the_stack_rows_it_counts() {
    let (_, base) = etw::read(PROFILE.as_bytes()).unwrap();
    let dump = PROFILE.replace("EndHeader\n", "EndHeader\nStack,0,7,0x1000\n")
        + "Stack,100,7,0x1000\nStack,invalid,7,0x1000\n";
    let (_, c) = etw::read(dump.as_bytes()).unwrap();
    let mut lines = Vec::new();
    etw::report_to(&c, None, None, &[], &[], |line| lines.push(line));
    assert_eq!((c.events, c.first_us, c.last_us), (base.events + 2, Some(0), 100));
    assert_eq!(lines[1], "headline event count and span include 8 Stack frame rows");
}

#[test]
fn colliding_sample_keys_are_ambiguous_even_with_an_earlier_attached_frame() {
    let dump = PROFILE.replace("SampledProfile,14,0,0xffff800000000020,Idle (0)",
        "SampledProfile,14,0,0xffff800000000020,Idle (0)\nStack,14,0,0xffff800000000020\n\
         SampledProfile,14,0,0xffff800000000030,Idle (0)\nStack,14,0,0xffff800000000030\n\
         SampledProfile,14,0,0xffff800000000040,Idle (0)");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "SampledProfile whole machine: 4 samples without a stack");
    has(&lines, "SampledProfile whole machine: 3 samples with ambiguous linkage");
    has(&lines, "SampledProfile Idle: 0 samples without a stack");
    has(&lines, "SampledProfile Idle: 3 samples with ambiguous linkage");
    has(&lines, "Stack whole machine: 3 unattached frame rows");
}

#[test]
fn module_lines_require_a_recognized_image_layout_and_at_least_one_mapping() {
    let no_rows = PROFILE.lines().filter(|line| !line.starts_with("ImageLoad,4,")
        && !line.starts_with("ImageLoad,5,") && !line.starts_with("ImageLoad,6,"))
        .collect::<Vec<_>>().join("\n");
    for (dump, message) in [
        (PROFILE.replace("ImageLoad,", "OtherImageEvent,"), "modules unavailable: no recognized image-load event in the dump header (e.g. ImageLoad or I-Start)"),
        (no_rows, "modules unavailable: no images mapped from image-load rows (e.g. ImageLoad or I-Start)"),
        (PROFILE.replace(",0x1000,C:", ",0,C:").replace(",0x1000,filter.sys", ",0,filter.sys"),
            "modules unavailable: no images mapped from image-load rows (e.g. ImageLoad or I-Start)"),
    ] {
        let lines = fixture_lines(&dump, true, false, None);
        has(&lines, message);
        assert_eq!(lines.iter().filter(|line| line.as_str() == message).count(), 1);
        has(&lines, "SampledProfile tree: 2 kernel, 1 user");
        assert!(!lines.iter().any(|line| line.contains("(exclusive)") || line.contains("(inclusive)")));
    }
}

#[test]
fn assumed_image_event_names_map_loads_and_unloads() {
    let dump = PROFILE.replace("ImageLoad,TimeStamp,Process Name ( PID),ImageBase,ImageSize,FileName",
        "I-Start,TimeStamp,Process Name ( PID),BaseAddress,ImageSize,FileName\n\
         I-DCStart,TimeStamp,Process Name ( PID),BaseAddress,ImageSize,FileName\n\
         I-DCEnd,TimeStamp,Process Name ( PID),BaseAddress,ImageSize,FileName\n\
         I-End,TimeStamp,Process Name ( PID),BaseAddress")
        .replace("ImageLoad,4,", "I-DCStart,4,")
        .replace("ImageLoad,5,", "I-Start,5,")
        .replace("ImageLoad,6,", "I-DCEnd,6,")
        .replace("SampledProfile,19,", "I-End,18,System (4),0xffff800000001000\nSampledProfile,19,");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "tree kernel IP (exclusive) ntoskrnl.exe: 1 (50.0 %)");
    has(&lines, "tree kernel IP (exclusive) (unmapped): 1 (50.0 %)");
    has(&lines, "tree user stack module (inclusive) child.exe: 1 (50.0 %)");
}

#[test]
fn assumed_sample_and_stack_columns_preserve_strict_linkage() {
    let dump = PROFILE.replace("InstructionPointer", "PrgrmCtr")
        .replace("Stack,TimeStamp,ThreadID,Address", "Stack,TimeStamp,ThreadID,No.,Address,Image!Function")
        .replace("Stack,10,7,0xffff800000000000\nStack,10,7,0xffff800000000001\nStack,10,7,0xffff800000001000\nStack,10,7,0x1000\nStack,10,77,0x1000\n",
            "Stack,10,7,0,0xffff800000000000,ntoskrnl.exe!Unknown\n\
             Stack,10,7,1,0xffff800000001000,filter.sys!Unknown\n\
             Stack,10,7,2,0x1000,child.exe!Unknown\n\
             Stack,9,7,0,0x1000,child.exe!Unknown\n")
        .replace("Stack,19,7,0xffff800000001001", "Stack,19,7,0,0xffff800000001001,filter.sys!Unknown");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "SampledProfile tree: 1 samples without a stack");
    has(&lines, "tree kernel stack module (inclusive) filter.sys: 2 (100.0 %)");
    has(&lines, "Stack whole machine: 1 unattached frame rows");
}

#[test]
fn sampled_profile_requires_unit_count_when_the_column_exists() {
    let dump = PROFILE.lines().map(|line| {
        if line.starts_with("SampledProfile,TimeStamp,") { format!("{line},Count") }
        else if line.starts_with("SampledProfile,") { format!("{line},1") }
        else { line.into() }
    }).collect::<Vec<_>>().join("\n");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "SampledProfile tree: 2 kernel, 1 user");
    for count in ["0", "2", "", "unexpected"] {
        let dump = dump.replace("Idle (0),1", &format!("Idle (0),{count}"));
        let lines = fixture_lines(&dump, true, false, None);
        has(&lines, "SampledProfile unavailable: every Count must equal 1");
        assert!(!lines.iter().any(|line| line.contains("SampledProfile tree:")));
        has(&lines, "Stack whole machine: 1 unattached frame rows");
    }
}

const WAIT: &str = "BeginHeader
P-Start,TimeStamp,Process Name ( PID),ParentPID
P-End,TimeStamp,Process Name ( PID)
SysCallEnter,TimeStamp,Process Name ( PID),Image!Function
FileIoRead,TimeStamp,Process Name ( PID)
FileIoCleanup,TimeStamp,Process Name ( PID)
FileIoName,TimeStamp,Process Name ( PID)
FileIoUnexpected,TimeStamp,Process Name ( PID)
ReadyThread,TimeStamp,Process Name ( PID),TThreadId,Readying Context
CSwitch,TimeStamp,New Process Name ( PID),New TID,Old Process Name ( PID),Old TID,OldState,OldWaitReason
EndHeader
P-Start,1,root.exe (10),99
P-Start,2,child.exe (11),10
P-Start,3,MsMpEng.exe (20),4
SysCallEnter,4,child.exe (11),ntoskrnl.exe!Unknown
CSwitch,5,child.exe (11),7,Idle (0),0,Ready,
CSwitch,10,other.exe (21),8,child.exe (11),7,Waiting,Executive
ReadyThread,15,MsMpEng.exe (20),7,
CSwitch,20,child.exe (11),7,other.exe (21),8,Ready,
FileIoRead,21,child.exe (11)
FileIoCleanup,22,child.exe (11)
FileIoName,23,child.exe (11)
FileIoUnexpected,24,child.exe (11)
CSwitch,25,System (4),9,child.exe (11),7,5,DelayExecution
CSwitch,27,child.exe (11),70,Idle (0),0,Ready,
P-End,30,root.exe (10)
CSwitch,35,Idle (0),0,child.exe (11),70,Ready,
CSwitch,40,child.exe (11),7,System (4),9,Ready,
SysCallEnter,41,child.exe (11),ntoskrnl.exe!Unknown
FileIoRead,42,child.exe (11)
FileIoName,43,child.exe (11)
CSwitch,45,other.exe (21),8,child.exe (11),7,Waiting,Executive
ReadyThread,47,other.exe (21),7,
CSwitch,50,child.exe (11),7,other.exe (21),8,Ready,
CSwitch,55,System (4),9,child.exe (11),7,Waiting,Executive
ReadyThread,56,System (4),7,DPC
CSwitch,60,child.exe (11),7,System (4),9,Ready,
CSwitch,65,Idle (0),0,child.exe (11),7,Ready,
";

#[test]
fn waits_split_at_ready_thread_and_keep_unknown_and_reasons() {
    let lines = fixture_lines(WAIT, true, false, None);
    has(&lines, "waits tree, readied by MsMpEng.exe: 1 intervals, 5 us waiting, 5 us ready");
    has(&lines, "waits tree, readied by unknown: 1 intervals, 15 us waiting, 0 us ready");
    has(&lines, "waits tree, readied by Idle/interrupt or DPC: 1 intervals, 1 us waiting, 4 us ready");
    has(&lines, "waits tree, readied by rest: 1 intervals, 2 us waiting, 3 us ready");
    has(&lines, "tree other readying process other.exe: 2 us waiting");
    has(&lines, "tree wait reason Executive: 3 intervals, 8 us waiting, 12 us ready");
    assert!(!lines.iter().any(|line| line.starts_with("wait attribution caveat")));
    for (process, class) in [("root.exe (10)", "tree"), ("System (4)", "System"), ("Idle (0)", "Idle/interrupt or DPC")] {
        let changed = WAIT.replace("ReadyThread,15,MsMpEng.exe (20)", &format!("ReadyThread,15,{process}"));
        let lines = fixture_lines(&changed, true, false, None);
        let want = if class == "Idle/interrupt or DPC" {
            "waits tree, readied by Idle/interrupt or DPC: 2 intervals, 6 us waiting, 9 us ready".to_string()
        } else {
            format!("waits tree, readied by {class}: 1 intervals, 5 us waiting, 5 us ready")
        };
        has(&lines, &want);
    }
}

#[test]
fn lifetime_dumps_without_ready_thread_rows_refuse_wait_figures_once() {
    let message = "waits unavailable: no ReadyThread rows (DISPATCHER not traced)";
    for keep_header in [false, true] {
        let dump = WAIT.lines().filter(|line| {
            !line.starts_with("ReadyThread,") || (keep_header && line.starts_with("ReadyThread,TimeStamp,"))
        }).collect::<Vec<_>>().join("\n");
        let lines = fixture_lines(&dump, true, true, None);
        assert_eq!(lines.iter().filter(|line| line.as_str() == message).count(), 1);
        assert!(!lines.iter().any(|line| line != message && line.contains("waits ")));
        has(&lines, "within root lifetime: 1 system calls, 1 file requests (unvalidated list), 13 us scheduled CPU");
    }
}

#[test]
fn wait_attribution_explains_missing_context_and_keeps_flags_undecoded() {
    let no_context = WAIT.lines().map(|line| {
        if line.starts_with("ReadyThread,") { line.rsplit_once(',').unwrap().0 } else { line }
    }).collect::<Vec<_>>().join("\n");
    let message = "wait attribution caveat: waits readied from a DPC or interrupt are charged to the interrupted process";
    for (dump, detail) in [
        (no_context, "the readying-context column is not in this dump"),
        (WAIT.replace("Readying Context", "Flags").replace(",7,DPC", ",7,0x2"),
            "the readying-context column is not in this dump; the flags column is an assumed candidate and remains undecoded"),
    ] {
        let lines = fixture_lines(&dump, true, true, None);
        has(&lines, &format!("{message} ({detail})"));
        assert_eq!(lines.iter().filter(|line| line.starts_with(message)).count(), 1);
        has(&lines, "waits tree, readied by System: 1 intervals, 1 us waiting, 4 us ready");
        assert!(!lines.iter().any(|line| line.contains("readied by Idle/interrupt or DPC")));
    }
}

#[test]
fn assumed_wait_columns_work_and_missing_reasons_are_reported() {
    let dump = WAIT.replace("TThreadId", "Rdy TID").replace("OldWaitReason", "Wait Reason");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "waits tree, readied by MsMpEng.exe: 1 intervals, 5 us waiting, 5 us ready");
    has(&lines, "tree wait reason Executive: 3 intervals, 8 us waiting, 12 us ready");
    let lines = fixture_lines(&dump.replace("Wait Reason", "Unexpected"), true, false, None);
    let message = "wait reasons unavailable (no wait-reason column)";
    assert_eq!(lines.iter().filter(|line| line.as_str() == message).count(), 1);
    has(&lines, "waits tree, readied by MsMpEng.exe: 1 intervals, 5 us waiting, 5 us ready");
    assert!(!lines.iter().any(|line| line.contains("wait reason Executive")));
}

#[test]
fn a_preemption_discards_the_stale_wait_from_reversed_same_timestamp_switches() {
    let (header, _) = WAIT.split_once("EndHeader\n").unwrap();
    let dump = format!("{header}EndHeader\n\
        P-Start,1,root.exe (10),99\n\
        CSwitch,5,root.exe (10),7,Idle (0),0,Ready,\n\
        CSwitch,10,root.exe (10),7,other.exe (21),8,Ready,\n\
        CSwitch,10,System (4),9,root.exe (10),7,Waiting,Executive\n\
        ReadyThread,15,MsMpEng.exe (20),7,\n\
        CSwitch,20,Idle (0),0,root.exe (10),7,Ready,\n\
        CSwitch,25,root.exe (10),7,Idle (0),0,Ready,\n\
        P-End,30,root.exe (10)\n");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "waits tree: 0 intervals, 0 us waiting, 0 us ready");
    has(&lines, "waits whole machine: 0 intervals still open at trace end, 1 discarded at thread reuse or an inconsistent switch");
}

#[test]
fn per_class_waits_exclude_intervals_open_at_trace_boundaries() {
    let dump = WAIT.replace("CSwitch,5,", "ReadyThread,4,MsMpEng.exe (20),7,\nCSwitch,5,")
        + "CSwitch,67,child.exe (11),7,Idle (0),0,Ready,\n\
           CSwitch,70,Idle (0),0,child.exe (11),7,Waiting,Executive\n";
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "waits tree: 4 intervals, 23 us waiting, 12 us ready");
    has(&lines, "waits whole machine: 1 intervals still open at trace end, 0 discarded at thread reuse or an inconsistent switch");
}

#[test]
fn root_split_counts_events_and_clips_cpu_and_waits_at_the_boundary() {
    let lines = fixture_lines(WAIT, true, true, None);
    for (part, cpu, unknown, other_file_events) in [("within root lifetime", 13, 5, 1), ("after root end", 20, 10, 0)] {
        has(&lines, &format!("{part}: 1 system calls, 1 file requests (unvalidated list), {cpu} us scheduled CPU"));
        has(&lines, &format!("{part}: {other_file_events} file handle cleanup and close"));
        has(&lines, &format!("{part}: 1 file name and rundown records"));
        has(&lines, &format!("{part}: {other_file_events} file events, unclassified"));
        has(&lines, &format!("{part} waits tree, readied by unknown: 1 intervals, {unknown} us waiting, 0 us ready"));
    }
    let lines = fixture_lines(PROFILE, true, true, None);
    has(&lines, "within root lifetime SampledProfile tree: 1 kernel, 1 user");
    has(&lines, "after root end SampledProfile tree: 1 kernel, 0 user");
}

#[test]
fn root_without_an_end_has_no_split() {
    let lines = fixture_lines(&WAIT.replace("P-End,30,root.exe (10)\n", ""), true, true, None);
    has(&lines, "root lifetime split unavailable: root has no end in the trace");
    assert!(!lines.iter().any(|line| line.starts_with("after root end")));
}

const COUNTER: &str = "M,0,sampler_pid,99
M,0,workload_pid,38368
M,0,workload_created,134413566765717888
M,508,window_start,508
M,559,window_end,559
M,560,workload_exit,0
M,561,done,561
S,507,0,0,134413566760000000
S,507.909,0,0,134413566763346545
S,508.1,0,0,134413566766000000
S,558.9,0,0,134413567273000000
S,559.300,0,0,134413567277251445
S,560,0,0,134413567280000000
";
const COUNTER_DUMP: &str = "BeginHeader
P-Start,TimeStamp,Process Name ( PID),ParentPID
SysCallEnter,TimeStamp,Process Name ( PID),Image!Function
FileIoRead,TimeStamp,Process Name ( PID)
CSwitch,TimeStamp,New Process Name ( PID),New TID,Old Process Name ( PID),Old TID
EndHeader
SysCallEnter,3614064,other.exe (11),ntoskrnl.exe!Unknown
SysCallEnter,3614065,other.exe (11),ntoskrnl.exe!Unknown
P-Start,3851199,workload.exe (38368),99
FileIoRead,4000000,other.exe (11)
CSwitch,4000001,workload.exe (38368),7,Idle (0),0
CSwitch,4000007,Idle (0),0,workload.exe (38368),7
SysCallEnter,55004555,workload.exe (38368),ntoskrnl.exe!Unknown
SysCallEnter,55004556,workload.exe (38368),ntoskrnl.exe!Unknown
";

#[test]
fn counter_window_maps_same_2_endpoints_and_counts_machine_rows() {
    let lines = fixture_lines(COUNTER_DUMP, false, false, Some(COUNTER));
    has(&lines, "counter window in trace time: 3614065-55004555 us");
    has(&lines, "counter window whole machine system calls: 2");
    has(&lines, "counter window whole machine file requests (unvalidated list): 1");
    has(&lines, "counter window whole machine scheduled CPU, idle excluded: 6 us");
}

#[test]
fn counter_window_refuses_when_the_workload_start_is_missing() {
    let dump = COUNTER_DUMP.replace("P-Start,3851199,workload.exe (38368),99\n", "");
    let lines = fixture_lines(&dump, false, false, Some(COUNTER));
    has(&lines, "counter window unavailable: workload P-Start is not in the trace");
}

#[test]
fn counter_window_uses_creation_filetime_to_distinguish_reused_pids() {
    let reused = "P-Start,3851199,workload.exe (38368),99\n";
    let dump = COUNTER_DUMP.replace(reused, &format!("P-Start,3615000,previous.exe (38368),99\n{reused}"));
    let lines = fixture_lines(&dump, false, false, Some(COUNTER));
    has(&lines, "counter window unavailable: workload P-Start is ambiguous in the trace");
    let dump = dump.replace("P-Start,TimeStamp,Process Name ( PID),ParentPID", "P-Start,TimeStamp,Process Name ( PID),ParentPID,CreateTime")
        .replace("previous.exe (38368),99\n", "previous.exe (38368),99,134413566763355888\n")
        .replace("workload.exe (38368),99\n", "workload.exe (38368),99,134413566765717888\n");
    let lines = fixture_lines(&dump, false, false, Some(COUNTER));
    has(&lines, "counter window in trace time: 3614065-55004555 us");
}

#[test]
fn refuses_missing_columns_and_keeps_other_sections() {
    for (event, column, dump, survivor) in [
        ("SampledProfile", "InstructionPointer", PROFILE, "Stack whole machine: 6 unattached frame rows"),
        ("Stack", "Address", PROFILE, "SampledProfile tree: 2 kernel, 1 user"),
        ("ReadyThread", "TThreadId", WAIT, "within root lifetime: 1 system calls, 1 file requests (unvalidated list), 13 us scheduled CPU"),
        ("CSwitch", "OldState", WAIT, "within root lifetime: 1 system calls, 1 file requests (unvalidated list), 13 us scheduled CPU"),
    ] {
        let changed = dump.replace(column, "Unexpected");
        let lines = fixture_lines(&changed, true, true, None);
        has(&lines, &format!("{event} has no '{column}' column"));
        has(&lines, survivor);
        if matches!(event, "ReadyThread" | "CSwitch") {
            assert!(!lines.iter().any(|line| line.contains("waits tree:")));
        }
    }
}

// Pointed check of 2026-12-10: profile rows must not create process
// instances in the existing reader, so its figures and root lookups are the
// same with and without them. Both dumps are the reviewer's probes s1 and s4.
const SAMPLE_BEFORE_ANY_START: &str = "BeginHeader
P-DCStart,TimeStamp,Process Name ( PID),ParentPID,SessionID
P-Start,TimeStamp,Process Name ( PID),ParentPID,SessionID
P-End,TimeStamp,Process Name ( PID),ParentPID,SessionID
SampledProfile,TimeStamp,ThreadID,InstructionPointer,Process Name ( PID)
FileIoRead,TimeStamp,Process Name ( PID),ThreadID,LoggingProcessName ( PID)
EndHeader
P-DCStart,1,other.exe (200),4,1
P-Start,2,root.exe (10),99,1
SampledProfile,3,7,0x1000,ghost.exe (50)
P-End,4,ghost.exe (50),1,1
FileIoRead,5,late.exe (50),1,x (1)
FileIoRead,6,root.exe (10),1,x (1)
";

const SAMPLE_NAMES_PID_FIRST: &str = "BeginHeader
P-Start,TimeStamp,Process Name ( PID),ParentPID,SessionID
SampledProfile,TimeStamp,ThreadID,InstructionPointer,Process Name ( PID)
FileIoRead,TimeStamp,Process Name ( PID),ThreadID,LoggingProcessName ( PID)
EndHeader
P-Start,2,root.exe (10),99,1
SampledProfile,3,7,0x1000,Unknown (60)
FileIoRead,5,tool.exe (60),1,x (1)
FileIoRead,6,root.exe (10),1,x (1)
";

fn old_report(dump: &str) -> Vec<String> {
    let (_, c) = etw::read(dump.as_bytes()).unwrap();
    let mut lines = Vec::new();
    etw::report_to(&c, None, None, &[], &[], |line| lines.push(line));
    for i in &c.insts {
        lines.push(format!("instance {} {} after_end_of {:?}", i.pid, i.name, i.after_end_of));
    }
    let tool = etw::roots_by_name(&c, "tool.exe");
    lines.push(format!("roots named tool.exe: {}", tool.len()));
    lines
}

fn without_profile_rows(dump: &str) -> String {
    dump.lines().filter(|l| !l.starts_with("SampledProfile,") || l.contains("TimeStamp"))
        .map(|l| format!("{l}\n")).collect()
}

#[test]
fn profile_rows_leave_the_existing_report_unchanged() {
    for dump in [SAMPLE_BEFORE_ANY_START, SAMPLE_NAMES_PID_FIRST] {
        let (with, without) = (old_report(dump), old_report(&without_profile_rows(dump)));
        // The headline counts every timestamped row, profile rows included.
        let rows = dump.lines().filter(|l| l.starts_with("SampledProfile,") && !l.contains("TimeStamp")).count();
        let events = |l: &str| l.split(", ").find_map(|p| p.strip_suffix(" events")).unwrap().parse::<usize>().unwrap();
        assert_eq!(events(&with[0]), events(&without[0]) + rows);
        assert_eq!(with[1..], without[1..]);
    }
}

// Pointed check of 2026-12-10, settled: profile-named rows that the header
// does not describe are counted as HEAD counted them (undecoded events with
// a timestamp), so the headline figures do not shift.
#[test]
fn undescribed_profile_rows_count_as_undecoded_events_as_before() {
    let dump = "BeginHeader
P-Start,TimeStamp,Process Name ( PID),ParentPID,SessionID
FileIoRead,TimeStamp,Process Name ( PID),ThreadID,LoggingProcessName ( PID)
EndHeader
P-Start,2,root.exe (10),99,1
FileIoRead,5,root.exe (10),1,x (1)
Stack,9,7,0x1000
SampledProfile,10,7,0x1000,root.exe (10)
ReadyThread,11,7,root.exe (10)
";
    let (_, c) = etw::read(dump.as_bytes()).unwrap();
    assert_eq!((c.events, c.malformed_rows, c.first_us, c.last_us), (5, 0, Some(2), 11));
}

// Review of 2026-12-11, finding 1: the scanner's samples are compared with
// the tree's over one named build interval, not over the whole trace.
const SCANNER: &str = "BeginHeader
P-Start,TimeStamp,Process Name ( PID),ParentPID
P-End,TimeStamp,Process Name ( PID)
SampledProfile,TimeStamp,ThreadID,InstructionPointer,Process Name ( PID)
EndHeader
P-Start,1,MsMpEng.exe (20),4
SampledProfile,2,8,0x1000,MsMpEng.exe (20)
P-Start,3,root.exe (10),99
SampledProfile,4,7,0x1000,root.exe (10)
P-End,5,root.exe (10)
SampledProfile,6,8,0x1000,MsMpEng.exe (20)
";

#[test]
fn scanner_samples_are_reported_over_the_root_lifetime_beside_the_tree() {
    let lines = fixture_lines(SCANNER, true, true, None);
    has(&lines, "SampledProfile MsMpEng.exe: 0 kernel, 2 user");
    has(&lines, "within root lifetime SampledProfile tree: 0 kernel, 1 user");
    has(&lines, "within root lifetime SampledProfile MsMpEng.exe: 0 kernel, 0 user");
    has(&lines, "after root end SampledProfile MsMpEng.exe: 0 kernel, 1 user");
}

#[test]
fn counter_window_reports_samples_per_class() {
    let dump = COUNTER_DUMP.replace("EndHeader\n",
        "SampledProfile,TimeStamp,ThreadID,InstructionPointer,Process Name ( PID)\nEndHeader\n")
        .replace("FileIoRead,4000000,", "SampledProfile,3614000,8,0x1000,MsMpEng.exe (20)\n\
            SampledProfile,4000002,8,0x1000,MsMpEng.exe (20)\nFileIoRead,4000000,");
    let lines = fixture_lines(&dump, false, false, Some(COUNTER));
    has(&lines, "counter window SampledProfile whole machine: 0 kernel, 1 user");
    has(&lines, "counter window SampledProfile MsMpEng.exe: 0 kernel, 1 user");
}

// Finding 5: the counter window applies the sampler's own validity checks.
#[test]
fn a_flagged_sampler_run_is_refused_by_both_entry_points() {
    let failed = COUNTER.replace("M,560,workload_exit,0\n", "M,560,workload_exit,1\n").replace("M,561,done,561\n", "");
    let window = CounterWindow::from_csv(&failed, false).err().expect("a flagged run must be refused");
    let cli = crate::analyze(&crate::parse(&failed).unwrap(), &["--workload".into()]).unwrap_err();
    assert_eq!(window, cli);
    assert!(window.contains("workload_exit is 1") && window.contains("done"), "{window}");
    let lines = fixture_with(COUNTER_DUMP, false, false, Some(CounterWindow::from_csv(&failed, true).unwrap()));
    has(&lines, "counter window FLAGGED: workload_exit is 1: the workload failed");
    has(&lines, "counter window FLAGGED: no done mark: the sampler did not finish");
    has(&lines, "counter window in trace time: 3614065-55004555 us");
    let clean = fixture_lines(COUNTER_DUMP, false, false, Some(COUNTER));
    assert!(!clean.iter().any(|line| line.contains("FLAGGED")));
}

// Finding 6: a frame printed after its sample resolves against the images
// mapped at the sample's time.
const DELAYED: &str = "BeginHeader
P-Start,TimeStamp,Process Name ( PID),ParentPID
SampledProfile,TimeStamp,ThreadID,InstructionPointer,Process Name ( PID)
Stack,TimeStamp,EventTimeStamp,ThreadID,Address
ImageLoad,TimeStamp,Process Name ( PID),ImageBase,ImageSize,FileName
ImageUnload,TimeStamp,Process Name ( PID),ImageBase
EndHeader
P-Start,1,root.exe (10),99
ImageLoad,2,System (4),0xffff800000000000,0x1000,old.sys
SampledProfile,5,7,0xffff800000000000,root.exe (10)
ImageUnload,6,System (4),0xffff800000000000
ImageLoad,7,System (4),0xffff800000000000,0x1000,new.sys
Stack,8,5,7,0xffff800000000010
";

#[test]
fn delayed_frames_resolve_against_the_mapping_at_the_sample_time() {
    let lines = fixture_lines(DELAYED, true, false, None);
    has(&lines, "tree kernel stack module (inclusive) old.sys: 1 (100.0 %)");
    assert!(!lines.iter().any(|line| line.contains("new.sys")), "{lines:#?}");
    // A frame linked to a time before any image at that base stays unmapped.
    let early = DELAYED.replace("ImageLoad,2,System (4),0xffff800000000000,0x1000,old.sys\n", "")
        .replace("ImageUnload,6,System (4),0xffff800000000000\n", "")
        .replace("ImageLoad,7,", "ImageLoad,2,System (4),0xffff800000001000,0x1000,other.sys\nImageLoad,7,");
    let lines = fixture_lines(&early, true, false, None);
    has(&lines, "tree kernel stack module (inclusive) (unmapped): 1 (100.0 %)");
    assert!(!lines.iter().any(|line| line.contains("new.sys")), "{lines:#?}");
}

// Finding 7: linkage does not depend on the row order at a shared timestamp.
#[test]
fn a_frame_before_its_sample_at_the_same_timestamp_still_attaches() {
    let reversed = PROFILE.replace("SampledProfile,19,7,0xffff800000001000,child.exe (11)\nStack,19,7,0xffff800000001001",
        "Stack,19,7,0xffff800000001001\nSampledProfile,19,7,0xffff800000001000,child.exe (11)");
    assert_ne!(reversed, PROFILE);
    assert_eq!(fixture_lines(&reversed, true, false, None), fixture_lines(PROFILE, true, false, None));
    let colliding = |first_frame_before: bool| {
        let first = if first_frame_before {
            "Stack,14,0,0xffff800000000020\nSampledProfile,14,0,0xffff800000000020,Idle (0)\n"
        } else {
            "SampledProfile,14,0,0xffff800000000020,Idle (0)\nStack,14,0,0xffff800000000020\n"
        };
        PROFILE.replace("SampledProfile,14,0,0xffff800000000020,Idle (0)\n", &format!("{first}\
            SampledProfile,14,0,0xffff800000000030,Idle (0)\nStack,14,0,0xffff800000000030\n\
            SampledProfile,14,0,0xffff800000000040,Idle (0)\n"))
    };
    for before in [false, true] {
        let lines = fixture_lines(&colliding(before), true, false, None);
        has(&lines, "SampledProfile Idle: 3 samples with ambiguous linkage");
        has(&lines, "Stack whole machine: 3 unattached frame rows");
    }
}

// Finding 8: an undecodable wait state is not a measured zero.
#[test]
fn undecodable_wait_states_are_not_reported_as_zero_waits() {
    let all_odd = WAIT.replace(",Waiting,", ",Odd,").replace(",Ready,", ",Odd,").replace(",5,DelayExecution", ",Odd,DelayExecution");
    let lines = fixture_lines(&all_odd, true, false, None);
    has(&lines, "waits unavailable: no decodable wait state on any non-idle switch-out");
    assert!(!lines.iter().any(|line| line.starts_with("waits tree")), "{lines:#?}");
    let mixed = WAIT.replace(",5,DelayExecution", ",Odd,DelayExecution");
    let lines = fixture_lines(&mixed, true, false, None);
    has(&lines, "waits partial: 1 non-idle switch-outs with an undecodable wait state are left out of every wait total");
    assert!(lines.iter().any(|line| line.starts_with("waits tree:")));
    let none = WAIT.replace(",Waiting,", ",Ready,").replace(",5,DelayExecution", ",Ready,DelayExecution");
    let lines = fixture_lines(&none, true, false, None);
    has(&lines, "waits tree: 0 intervals, 0 us waiting, 0 us ready");
    assert!(!lines.iter().any(|line| line.starts_with("waits partial") || line.starts_with("waits unavailable")));
}

// Finding 9: an image layout the dump describes wrongly costs only the
// module attribution.
#[test]
fn a_bad_image_layout_leaves_the_sample_counts() {
    let dump = PROFILE.replace("ImageLoad,TimeStamp,", "ImageLoad,Time,");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "ImageLoad has no 'TimeStamp' column");
    has(&lines, "SampledProfile tree: 2 kernel, 1 user");
    assert!(!lines.iter().any(|line| line.contains("(exclusive)") || line.contains("(inclusive)")));
}

// The 30 s test trace of 2026-12-11 (prof-test-1) settled two layouts the
// fixtures had assumed differently: image events carry BaseAddr and EndAddr
// (no size), and ReadyThread marks a ready from a DPC in an InDPC column.
#[test]
fn image_events_with_base_and_end_addresses_map_modules() {
    let real = "I-DCStart,TimeStamp,Process Name ( PID),BaseAddr,EndAddr,Checksum,TimeDateStamp,DefaultBase,FileName,Relocated,NT FileName";
    let dump = PROFILE.replace("ImageLoad,TimeStamp,Process Name ( PID),ImageBase,ImageSize,FileName", real)
        .replace("ImageLoad,4,System (4),0xffff800000000000,0x1000,C:\\Windows\\ntoskrnl.exe",
            "I-DCStart,4,Idle (0),0xffff800000000000,0xffff800000001000,0x1,0x2,0x0,\"C:\\WINDOWS\\system32\\ntoskrnl.exe\",,\"\\SystemRoot\\system32\\ntoskrnl.exe\"")
        .replace("ImageLoad,5,System (4),0xffff800000001000,0x1000,filter.sys",
            "I-DCStart,5,Idle (0),0xffff800000001000,0xffff800000002000,0x1,0x2,0x0,\"filter.sys\",,\"filter.sys\"")
        .replace("ImageLoad,6,child.exe (11),0x1000,0x1000,C:\\build\\child.exe",
            "I-DCStart,6,child.exe (11),0x1000,0x2000,0x1,0x2,0x1000,\"C:\\build\\child.exe\",,\"child.exe\"");
    assert!(!dump.contains("ImageLoad"), "{dump}");
    // The last byte of the final image is in it; its end address is not
    // (review of 2026-12-11: an end read as a size, or an extent one byte
    // short, must fail here).
    let dump = dump + "SampledProfile,20,7,0xffff800000001fff,child.exe (11)\n\
        SampledProfile,21,7,0xffff800000002000,child.exe (11)\n";
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "tree kernel IP (exclusive) filter.sys: 2 (50.0 %)");
    has(&lines, "tree kernel IP (exclusive) (unmapped): 1 (25.0 %)");
    has(&lines, "tree kernel IP (exclusive) ntoskrnl.exe: 1 (25.0 %)");
    has(&lines, "tree kernel stack module (inclusive) filter.sys: 2 (100.0 %)");
    has(&lines, "tree user stack module (inclusive) child.exe: 1 (50.0 %)");
}

#[test]
fn an_in_dpc_column_marks_readies_from_a_dpc() {
    let dump = WAIT.replace("Readying Context", "InDPC").replace(",7,DPC", ",7,InDPC");
    let lines = fixture_lines(&dump, true, false, None);
    has(&lines, "waits tree, readied by Idle/interrupt or DPC: 1 intervals, 1 us waiting, 4 us ready");
    has(&lines, "waits tree, readied by MsMpEng.exe: 1 intervals, 5 us waiting, 5 us ready");
    assert!(!lines.iter().any(|line| line.starts_with("wait attribution caveat")));
}
