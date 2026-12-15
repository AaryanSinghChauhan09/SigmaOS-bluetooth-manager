#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-bluetooth-manager — Bluetooth adapter control via bluetoothctl.
//!
//! usage: sigmaos-bluetooth-manager <command>
//!   show                          controller state
//!   power <on|off>
//!   discoverable <on|off>
//!   pairable <on|off>
//!   connectable <on|off>
//!   discoverable-timeout <secs>
//!   scan <seconds>                discovery scan
//!   devices [paired|connected|all]
//!   info <address>
//!   pair <address>
//!   remove <address>

use std::process::ExitCode;
use std::time::Duration;

use sigmaos_bluetooth_manager::BluetoothManager;

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-bluetooth-manager: {msg}");
    ExitCode::FAILURE
}

const USAGE: &str = "usage: sigmaos-bluetooth-manager <command>\n\
         \n\
         commands:\n\
         \x20 show\n\
         \x20 power|discoverable|pairable|connectable <on|off>\n\
         \x20 discoverable-timeout <secs>\n\
         \x20 scan <seconds>\n\
         \x20 devices [paired|connected|all]\n\
         \x20 info <address>\n\
         \x20 pair <address>\n\
         \x20 remove <address>";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn help() -> ! {
    println!("{USAGE}");
    std::process::exit(0);
}

fn bool_arg(v: Option<&String>) -> Option<bool> {
    match v.map(String::as_str) {
        Some("on") | Some("1") | Some("yes") => Some(true),
        Some("off") | Some("0") | Some("no") => Some(false),
        _ => None,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        help();
    }
    let mgr = BluetoothManager::new();
    let Some(cmd) = args.first().map(String::as_str) else {
        usage()
    };
    let rest = &args[1..];

    match cmd {
        "show" => match mgr.show() {
            Ok(st) => {
                println!("Address: {}", st.address.unwrap_or_default());
                println!("Alias: {}", st.alias.unwrap_or_default());
                println!("Powered: {}", st.powered);
                println!("Discoverable: {}", st.discoverable);
                println!("Pairable: {}", st.pairable);
                println!("Connectable: {}", st.connectable);
                if let Some(t) = st.discoverable_timeout_secs {
                    println!("DiscoverableTimeout: {t}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        "power" | "discoverable" | "pairable" | "connectable" => {
            let Some(on) = bool_arg(rest.first()) else {
                usage()
            };
            let res = match cmd {
                "power" => mgr.power(on),
                "discoverable" => mgr.discoverable(on),
                "pairable" => mgr.pairable(on),
                _ => mgr.connectable(on),
            };
            match res {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(e),
            }
        }
        "discoverable-timeout" => match rest.first().and_then(|s| s.parse::<u32>().ok()) {
            Some(t) => match mgr.set_discoverable_timeout(t) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(e),
            },
            None => usage(),
        },
        "scan" => match rest.first().and_then(|s| s.parse::<u64>().ok()) {
            Some(secs) => match mgr.discover(Duration::from_secs(secs)) {
                Ok(devs) => {
                    for d in &devs {
                        println!("{}\t{}", d.address, d.name);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            },
            None => usage(),
        },
        "devices" => {
            let which = rest.first().map(String::as_str).unwrap_or("all");
            let res = match which {
                "paired" => mgr.devices_paired(),
                "connected" => mgr.devices_connected(),
                "all" => mgr.devices_all(),
                _ => return fail(format!("bad devices filter {which}")),
            };
            match res {
                Ok(devs) => {
                    for d in &devs {
                        println!("{}\t{}\t{}", d.category, d.address, d.name);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "info" => match rest.first() {
            Some(addr) => match mgr.info(addr) {
                Ok(t) => {
                    print!("{t}");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            },
            None => usage(),
        },
        "pair" | "remove" => match rest.first() {
            Some(addr) => {
                let res = if cmd == "pair" {
                    mgr.pair(addr)
                } else {
                    mgr.remove(addr)
                };
                match res {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => fail(e),
                }
            }
            None => usage(),
        },
        _ => usage(),
    }
}
