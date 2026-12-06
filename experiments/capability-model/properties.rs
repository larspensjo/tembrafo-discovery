// Random property test of the capability model with devices (R06, I06,
// I15), items 4 and 5 of the capability-layer step
// (README.md#item-4-random-operation-sequences). It drives the model of
// devices.rs (devices_caps.rs, included unchanged in behaviour) with
// random operation sequences from a small built-in generator, and checks
// every step against the harness's own record: the capabilities each
// subject may hold, the bytes physical memory should hold, and the work
// the simulated device was given and actually finished. No crates and no
// unsafe code; `rustc` alone builds it.
//
// Usage:
//   properties.exe                 run both configurations and the chosen
//                                  scenarios, print a summary
//   properties.exe <config> <seed> replay one sequence step by step
// where <config> is `full` or `single` and <seed> is decimal or 0x-hex.
//
// The test build (`rustc --test`) runs the same two configurations and
// three chosen scenarios. A build with `--cfg forged_completion` lets the
// driver write completion rings, and builds with `--cfg break_<rule>`
// undo one rule of the model. A failure names its build; to replay it,
// build this file without `--test` and with the same `--cfg`, because the
// generator's weights depend on the build.

// The harness calls most of the model, but not the parts that only
// devices.rs's own run and tests use.
#[allow(dead_code)]
#[path = "devices_caps.rs"]
mod caps;

#[path = "properties_harness.rs"]
mod harness;

use harness::{build, replay, run, scenario, Config, SCENARIOS};

fn parse_seed(text: &str) -> Option<u64> {
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(&hex.replace('_', ""), 16).ok(),
        None => text.replace('_', "").parse().ok(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => {
            let mut failed = false;
            println!("build: {}", build());
            for config in [Config::full(), Config::single()] {
                let summary = run(&config);
                print!("{}", summary);
                failed |= summary.failure().is_some();
            }
            for name in SCENARIOS {
                match scenario(name) {
                    Ok(()) => println!("scenario {}: no violation", name),
                    Err(e) => {
                        println!("{}", e);
                        failed = true;
                    }
                }
            }
            if failed {
                std::process::exit(1);
            }
        }
        [name, seed] => match (Config::named(name), parse_seed(seed)) {
            (Some(config), Some(seed)) => {
                if replay(&config, seed).is_some() {
                    std::process::exit(1);
                }
            }
            _ => {
                eprintln!("usage: properties [full|single <seed>]");
                std::process::exit(2);
            }
        },
        _ => {
            eprintln!("usage: properties [full|single <seed>]");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::harness::{run, scenario, Config, SCENARIOS};

    /// Three subjects and two devices: device 0 has three queues, two of
    /// them sharing ring 0, and two tags per queue; device 1 has one
    /// queue. Every property must hold in every sequence, and the run
    /// must reuse a command identifier past the 16-completion generation
    /// wrap for a frame in another untyped region.
    #[test]
    fn random_sequences_keep_the_properties() {
        let summary = run(&Config::full());
        print!("{}", summary);
        if let Some(failure) = summary.failure() {
            panic!("{}", failure);
        }
    }

    /// Two subjects and one device with one queue of depth one, so that at
    /// most one command is ever outstanding.
    #[test]
    fn one_outstanding_command() {
        let summary = run(&Config::single());
        print!("{}", summary);
        if let Some(failure) = summary.failure() {
            panic!("{}", failure);
        }
    }

    /// Chosen cases the random sequences may reach only rarely or end
    /// before checking: two outstanding commands and one ring entry, a
    /// freed hole below the watermark that overlaps no live object, and a
    /// posted, unread command whose mapping is gone.
    #[test]
    fn chosen_scenarios_keep_the_properties() {
        let failures: Vec<String> = SCENARIOS.iter().filter_map(|&name| scenario(name).err()).collect();
        if !failures.is_empty() {
            panic!("{}", failures.join("\n"));
        }
    }
}
