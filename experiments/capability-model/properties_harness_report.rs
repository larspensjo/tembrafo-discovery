//! The harness's properties, build settings and violations (mod report of properties_harness.rs).

use std::fmt;

/// The properties the test checks after every step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    /// Memory changes only through a write the record allows, and a
    /// subject's capabilities disappear only by its own delete or by a
    /// revoke of an ancestor.
    Integrity,
    /// No subject holds a capability, right, badge or mapping that the
    /// record does not allow, and no operation succeeds without the
    /// authority it needs.
    Confinement,
    /// No object is placed over memory that a live capability still
    /// names; for a frame with a live device mapping this is "reclaimed
    /// while mapped".
    Reclaim,
    /// No I/O address is given to a new mapping while an outstanding
    /// command names it: one the device is working on, or one whose
    /// completion it posted but the kernel has not yet read.
    AddressReuse,
    /// A completion retires at most one command: the one the device
    /// finished and reported under that key. A new command's CID names a
    /// free tag of a live queue with the tag's current generation.
    Completion,
    /// Reset evidence returns exactly the commands it stops, each lost
    /// write with the bytes it was submitted with.
    ResetEvidence,
}

/// Every `--cfg` setting the test knows, and whether this build has it.
/// The generator's weights depend on the build, so a replay needs the
/// same one.
const BUILD_SETTINGS: [(&str, bool); 29] = [
    ("forged_completion", cfg!(forged_completion)),
    ("break_revoke", cfg!(break_revoke)),
    ("break_rights", cfg!(break_rights)),
    ("break_reset_zero", cfg!(break_reset_zero)),
    ("break_watermark", cfg!(break_watermark)),
    ("break_receiver", cfg!(break_receiver)),
    ("break_reparent", cfg!(break_reparent)),
    ("break_revoke_first", cfg!(break_revoke_first)),
    ("break_untyped_full", cfg!(break_untyped_full)),
    ("break_copy_watermark", cfg!(break_copy_watermark)),
    ("break_align", cfg!(break_align)),
    ("break_map_child", cfg!(break_map_child)),
    ("break_map_parent", cfg!(break_map_parent)),
    ("break_copy_mapping", cfg!(break_copy_mapping)),
    ("break_invalidate", cfg!(break_invalidate)),
    ("break_map_rights", cfg!(break_map_rights)),
    ("break_wrong_device", cfg!(break_wrong_device)),
    ("break_quarantine", cfg!(break_quarantine)),
    ("break_quarantine_last", cfg!(break_quarantine_last)),
    ("break_quarantine_posted", cfg!(break_quarantine_posted)),
    ("break_wrong_ring", cfg!(break_wrong_ring)),
    ("break_generation", cfg!(break_generation)),
    ("break_reap_extra", cfg!(break_reap_extra)),
    ("break_epoch", cfg!(break_epoch)),
    ("break_epoch_any", cfg!(break_epoch_any)),
    ("break_payload", cfg!(break_payload)),
    ("break_payload_prefix", cfg!(break_payload_prefix)),
    ("break_reset_rings", cfg!(break_reset_rings)),
    ("break_reset_scope", cfg!(break_reset_scope)),
];

/// The `--cfg` settings of this build, as rustc arguments.
pub fn build() -> String {
    let set: Vec<String> = BUILD_SETTINGS.iter().filter(|b| b.1).map(|b| format!("--cfg {}", b.0)).collect();
    if set.is_empty() {
        "no --cfg".to_string()
    } else {
        set.join(" ")
    }
}

#[derive(Clone, Debug)]
pub struct Violation {
    /// A chosen scenario, not a seeded sequence.
    pub scenario: bool,
    pub config: &'static str,
    pub seed: u64,
    pub step: usize,
    pub property: Property,
    pub what: String,
    pub op: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.scenario {
            return write!(f, "violation of {:?} in scenario {} at step {}: {}\n  step: {}", self.property, self.config, self.step, self.what, self.op);
        }
        write!(
            f,
            "violation of {:?} in config {} with seed {:#x} at step {} ({}): {}\n  step: {}\n  replay: build properties.rs without --test and with {}, then run: properties.exe {} {:#x}",
            self.property,
            self.config,
            self.seed,
            self.step,
            build(),
            self.what,
            self.op,
            build(),
            self.config,
            self.seed
        )
    }
}
