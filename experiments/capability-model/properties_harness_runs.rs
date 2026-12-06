//! The harness's configurations, summaries, runs and chosen scenarios (mod runs of properties_harness.rs).

use std::fmt;
use super::{Harness, Kind, Op, Stats, Step, Violation, WEIGHTS};

/// The test's configuration, chosen before the run.
pub struct Config {
    pub name: &'static str,
    pub subjects: usize,
    pub slots: usize,
    /// Per device: the completion ring of each submission queue, and the
    /// queue depth.
    pub devices: Vec<(Vec<usize>, usize)>,
    pub sequences: u64,
    pub steps: usize,
    pub first_seed: u64,
}

impl Config {
    pub fn full() -> Config {
        Config {
            name: "full",
            subjects: 3,
            slots: 20,
            devices: vec![(vec![0, 0, 1], 2), (vec![0], 2)],
            sequences: 1000,
            steps: 2000,
            first_seed: 0x2026_1206_0000_0000,
        }
    }

    pub fn single() -> Config {
        Config { name: "single", subjects: 2, slots: 12, devices: vec![(vec![0], 1)], sequences: 1000, steps: 2000, first_seed: 0x2026_1206_0001_0000 }
    }

    pub fn named(name: &str) -> Option<Config> {
        match name {
            "full" => Some(Config::full()),
            "single" => Some(Config::single()),
            _ => None,
        }
    }
}

pub struct Summary {
    config: Config,
    sequences_run: u64,
    stats: Stats,
    violation: Option<Violation>,
}

impl Summary {
    /// Why the test fails: a violation, or too little coverage.
    pub fn failure(&self) -> Option<String> {
        if let Some(v) = &self.violation {
            return Some(v.to_string());
        }
        if self.stats.wrap_reuses_disjoint == 0 {
            return Some(format!("config {}: no CID was reused past the generation wrap for a frame in a disjoint untyped region", self.config.name));
        }
        None
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let c = &self.config;
        let st = &self.stats;
        writeln!(
            f,
            "config {}: {} subjects, {} slots each, devices {:?}; {} of {} sequences of {} steps, seeds {:#x}..={:#x}",
            c.name,
            c.subjects,
            c.slots,
            c.devices,
            self.sequences_run,
            c.sequences,
            c.steps,
            c.first_seed,
            c.first_seed + c.sequences - 1
        )?;
        writeln!(f, "  steps run: {}", st.steps)?;
        let names: Vec<String> = WEIGHTS
            .iter()
            .enumerate()
            .filter(|(i, _)| st.attempted[*i] > 0)
            .map(|(i, (choice, _))| format!("{:?} {}/{}", choice, st.succeeded[i], st.attempted[i]))
            .collect();
        writeln!(f, "  operations (succeeded/attempted): {}", names.join(", "))?;
        writeln!(f, "  commands retired by completions: {}; most completions on one tag in a sequence: {}", st.retired, st.most_completions_on_a_tag)?;
        writeln!(
            f,
            "  CID reused past the 16-completion wrap: {}, of which from another untyped object: {}, of which from a disjoint region: {}; CID reused after reset evidence: {}",
            st.wrap_reuses, st.wrap_reuses_other_object, st.wrap_reuses_disjoint, st.reuses_after_reset_evidence
        )?;
        writeln!(
            f,
            "  most commands outstanding on one device: {}; maps while a posted, unread command held an unmapped address: {}",
            st.most_outstanding, st.maps_while_posted_held
        )?;
        writeln!(
            f,
            "  lost writes: {}, of which returned to a subject without Read to the frame: {}",
            st.lost_writes, st.payloads_to_non_readers
        )?;
        if let Some((seed, step)) = st.first_payload_to_non_reader {
            writeln!(f, "  first such lost write: seed {:#x}, step {}", seed, step)?;
        }
        writeln!(f, "  forged completions posted: {}; device accesses allowed by the record but refused: {}", st.forged, st.allowed_accesses_refused)?;
        match &self.violation {
            Some(v) => writeln!(f, "  {}", v.to_string().replace('\n', "\n  ")),
            None => writeln!(f, "  no violation"),
        }
    }
}

/// Run every sequence of a configuration, stopping at the first violation.
pub fn run(config: &Config) -> Summary {
    let mut stats = Stats::default();
    let mut violation = None;
    let mut sequences_run = 0;
    for i in 0..config.sequences {
        sequences_run += 1;
        violation = Harness::new(config, config.first_seed + i, &mut stats, false).sequence();
        if violation.is_some() {
            break;
        }
    }
    let config = Config { devices: config.devices.clone(), ..*config };
    Summary { config, sequences_run, stats, violation }
}

/// Run one sequence and print every step with the model's answer.
pub fn replay(config: &Config, seed: u64) -> Option<Violation> {
    let mut stats = Stats::default();
    let violation = Harness::new(config, seed, &mut stats, true).sequence();
    match &violation {
        Some(v) => println!("{}", v),
        None => println!("config {} seed {:#x}: {} steps, no violation", config.name, seed, config.steps),
    }
    violation
}

/// The chosen scenarios, each a fixed list of steps in configuration
/// `full` after the usual setup. Subject 0 holds the root untyped
/// capability in slot 0, the endpoints in slots 1 and 2, device 0 in
/// slot 3, device 1 (one queue of depth 2, ring 0) in slot 4, and the two
/// setup regions in slots 5 and 6; the model fills the first free slot.
/// Every step must succeed.
pub const SCENARIOS: [&str; 3] = ["two_outstanding_one_entry", "below_watermark_hole", "posted_address_held"];

fn scenario_steps(name: &str) -> Option<Vec<Step>> {
    let frame = |slot| Step::Retype { s: 0, untyped: slot, kind: Kind::Frame };
    let map = |frame| Step::Map { s: 0, device: 4, frame };
    let submit = |mapping| Step::Submit { s: 0, device: 4, mapping, queue: 0, op: Op::Read };
    Some(match name {
        // Two commands outstanding on one queue, one completion on the
        // ring: reading it must retire exactly one (finding 2).
        "two_outstanding_one_entry" => vec![frame(5), frame(5), map(7), map(8), submit(9), submit(10), Step::Finish { command: 0 }, Step::Reap { d: 1, ring: 0 }],
        // Two frames, the first deleted while the second lives: the next
        // frame must go past the watermark, not into the hole, which
        // overlaps no live object (finding 5).
        "below_watermark_hole" => vec![frame(5), frame(5), Step::Delete { s: 0, slot: 7 }, frame(5)],
        // A command's mapping is deleted and its completion posted but not
        // read: a new mapping must not take its address (finding 1).
        "posted_address_held" => vec![frame(5), frame(5), map(7), submit(9), Step::Delete { s: 0, slot: 9 }, Step::Finish { command: 0 }, map(8)],
        _ => return None,
    })
}

/// Run one chosen scenario. An error names the violation, or the step
/// the model refused.
pub fn scenario(name: &'static str) -> Result<(), String> {
    let steps = scenario_steps(name).ok_or_else(|| format!("no scenario {}", name))?;
    let config = Config { name, ..Config::full() };
    let mut stats = Stats::default();
    let mut h = Harness::new(&config, 0, &mut stats, false);
    h.scripted = true;
    h.check_state();
    if !h.setup() {
        return Err(h.violation.map_or_else(|| "the setup was refused".to_string(), |v| v.to_string()));
    }
    for step in steps {
        let what = step.describe();
        let ok = h.one(step);
        if let Some(v) = &h.violation {
            return Err(v.to_string());
        }
        if !ok {
            return Err(format!("scenario {}: step {} ({}) was refused", name, h.step, what));
        }
    }
    Ok(())
}
