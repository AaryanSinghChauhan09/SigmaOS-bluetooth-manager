#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-bluetooth-manager: Bluetooth adapter/controller management.
//!
//! Drives `bluetoothctl` (`SIGMAOS_BTCTL` overridable) to power the
//! controller on/off, toggle discoverable/pairable/connectable modes,
//! run discovery scans, and enumerate paired/known devices. Parser is
//! pure; every operation runs the real backend and fails fast.
//! Complements SigmaOS-bluetooth (per-device pairing) by owning the
//! adapter state machine.

use std::fmt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

#[derive(Debug)]
pub enum BtError {
    BackendNotFound,
    BackendFailed { stderr: String },
    Parse(String),
    NoController,
}

impl fmt::Display for BtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendNotFound => write!(f, "bluetoothctl not found"),
            Self::BackendFailed { stderr } => {
                write!(f, "bluetoothctl failed: {}", stderr.trim())
            }
            Self::Parse(m) => write!(f, "bluetoothctl output parse error: {m}"),
            Self::NoController => write!(f, "no bluetooth controller found"),
        }
    }
}

impl std::error::Error for BtError {}

/// Controller state parsed from `bluetoothctl show`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControllerState {
    pub address: Option<String>,
    pub alias: Option<String>,
    pub powered: bool,
    pub discoverable: bool,
    pub pairable: bool,
    pub connectable: bool,
    pub discoverable_timeout_secs: Option<u32>,
}

/// A known/paired device from `bluetoothctl devices` / `devices Paired`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDevice {
    pub address: String,
    pub name: String,
    /// "Device" (known), "Device Paired", etc. — the category word.
    pub category: String,
}

/// bluetoothctl backend handle.
pub struct BluetoothManager {
    bin: PathBuf,
}

impl BluetoothManager {
    /// `$SIGMAOS_BTCTL` override, else `bluetoothctl` on PATH.
    pub fn new() -> Self {
        let bin = std::env::var_os("SIGMAOS_BTCTL")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("bluetoothctl"));
        Self { bin }
    }

    fn run(&self, args: &[&str]) -> Result<String, BtError> {
        let out = Command::new(&self.bin)
            .args(args)
            .output()
            .map_err(|_| BtError::BackendNotFound)?;
        if !out.status.success() {
            return Err(BtError::BackendFailed {
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// `bluetoothctl show` — controller capabilities/state.
    pub fn show(&self) -> Result<ControllerState, BtError> {
        let text = self.run(&["show"])?;
        parse_show(&text)
    }

    /// Power the controller on/off.
    pub fn power(&self, on: bool) -> Result<(), BtError> {
        self.run(&["power", if on { "on" } else { "off" }])
            .map(|_| ())
    }

    /// Toggle discoverable mode (makes the adapter visible).
    pub fn discoverable(&self, on: bool) -> Result<(), BtError> {
        self.run(&["discoverable", if on { "on" } else { "off" }])
            .map(|_| ())
    }

    /// Toggle pairable mode.
    pub fn pairable(&self, on: bool) -> Result<(), BtError> {
        self.run(&["pairable", if on { "on" } else { "off" }])
            .map(|_| ())
    }

    /// Toggle connectable mode.
    pub fn connectable(&self, on: bool) -> Result<(), BtError> {
        self.run(&["connectable", if on { "on" } else { "off" }])
            .map(|_| ())
    }

    /// Discoverable timeout in seconds: `discoverable-timeout <secs>`.
    pub fn set_discoverable_timeout(&self, secs: u32) -> Result<(), BtError> {
        self.run(&["discoverable-timeout", &secs.to_string()])
            .map(|_| ())
    }

    /// Run a discovery scan for `dur` (bounded; bluetoothctl scans
    /// until `scan off`). Returns devices found during the window by
    /// diffing the device list before/after.
    pub fn discover(&self, dur: Duration) -> Result<Vec<BtDevice>, BtError> {
        let before: std::collections::BTreeSet<String> =
            self.devices_all()?.into_iter().map(|d| d.address).collect();
        self.run(&["scan", "on"])?;
        std::thread::sleep(dur);
        self.run(&["scan", "off"])?;
        let after = self.devices_all()?;
        Ok(after
            .into_iter()
            .filter(|d| !before.contains(&d.address))
            .collect())
    }

    /// `devices` — all known devices.
    pub fn devices_all(&self) -> Result<Vec<BtDevice>, BtError> {
        let text = self.run(&["devices"])?;
        Ok(parse_devices(&text))
    }

    /// `devices Paired` — paired devices only.
    pub fn devices_paired(&self) -> Result<Vec<BtDevice>, BtError> {
        let text = self.run(&["devices", "Paired"])?;
        Ok(parse_devices(&text))
    }

    /// `devices Connected` — connected devices only.
    pub fn devices_connected(&self) -> Result<Vec<BtDevice>, BtError> {
        let text = self.run(&["devices", "Connected"])?;
        Ok(parse_devices(&text))
    }

    /// Device info block: `info <address>`.
    pub fn info(&self, address: &str) -> Result<String, BtError> {
        self.run(&["info", address])
    }

    /// Pair with a device: `pair <address>`.
    pub fn pair(&self, address: &str) -> Result<(), BtError> {
        self.run(&["pair", address]).map(|_| ())
    }

    /// Remove a device: `remove <address>`.
    pub fn remove(&self, address: &str) -> Result<(), BtError> {
        self.run(&["remove", address]).map(|_| ())
    }
}

impl Default for BluetoothManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse `bluetoothctl show` output.
///
/// Real shape:
/// ```text
/// Controller E0:2E:0B:42:00:53 (public)
///     Manufacturer: 0x0002 (2)
///     Alias: hostname
///     Powered: yes
///     Discoverable: no
///     DiscoverableTimeout: 0x000000b4 (180)
///     Pairable: no
///     Connectable: yes
/// ```
pub fn parse_show(text: &str) -> Result<ControllerState, BtError> {
    let mut st = ControllerState::default();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Controller ") {
            // "E0:2E:0B:42:00:53 (public)"
            st.address = rest.split_whitespace().next().map(|s| s.to_string());
        } else if let Some(v) = t.strip_prefix("Alias:") {
            st.alias = Some(v.trim().to_string());
        } else if let Some(v) = t.strip_prefix("Powered:") {
            st.powered = v.trim() == "yes";
        } else if let Some(v) = t.strip_prefix("Discoverable:") {
            st.discoverable = v.trim() == "yes";
        } else if let Some(v) = t.strip_prefix("Pairable:") {
            st.pairable = v.trim() == "yes";
        } else if let Some(v) = t.strip_prefix("Connectable:") {
            st.connectable = v.trim() == "yes";
        } else if let Some(v) = t.strip_prefix("DiscoverableTimeout:") {
            // "0x000000b4 (180)" — prefer decimal in parens.
            if let Some(open) = v.find('(') {
                if let Some(close) = v[open..].find(')') {
                    st.discoverable_timeout_secs =
                        v[open + 1..open + close].trim().parse::<u32>().ok();
                }
            }
        }
    }
    if st.address.is_none() {
        return Err(BtError::NoController);
    }
    Ok(st)
}

/// Parse `bluetoothctl devices [Category]` output.
///
/// Real shape: `Device AA:BB:CC:DD:EE:FF Name Here`
/// Category variants: `Device Paired AA:... Name`, `Device Connected ...`.
pub fn parse_devices(text: &str) -> Vec<BtDevice> {
    let mut devs = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("Device") else {
            continue;
        };
        let rest = rest.trim();
        // Optional category words before the MAC address.
        let mut category = "Device".to_string();
        let mut tokens = rest.split_whitespace().peekable();
        // Skip category words until we hit a MAC (contains ':').
        let mut mac_and_name: Vec<&str> = Vec::new();
        while let Some(tok) = tokens.next() {
            if tok.contains(':') {
                mac_and_name.push(tok);
                mac_and_name.extend(tokens);
                break;
            } else {
                category = tok.to_string();
            }
        }
        if mac_and_name.is_empty() {
            continue;
        }
        let address = mac_and_name[0].to_string();
        let name = mac_and_name[1..].join(" ");
        let display = if name.is_empty() {
            address.clone()
        } else {
            name
        };
        devs.push(BtDevice {
            address,
            name: display,
            category,
        });
    }
    devs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_show() {
        let text = "Controller E0:2E:0B:42:00:53 (public)\n\tManufacturer: 0x0002 (2)\n\tAlias: myhost\n\tPowered: yes\n\tDiscoverable: no\n\tDiscoverableTimeout: 0x000000b4 (180)\n\tPairable: yes\n\tConnectable: yes\n";
        let st = parse_show(text).unwrap();
        assert_eq!(st.address.as_deref(), Some("E0:2E:0B:42:00:53"));
        assert_eq!(st.alias.as_deref(), Some("myhost"));
        assert!(st.powered);
        assert!(!st.discoverable);
        assert!(st.pairable);
        assert!(st.connectable);
        assert_eq!(st.discoverable_timeout_secs, Some(180));
    }

    #[test]
    fn test_parse_show_no_controller() {
        assert!(matches!(
            parse_show("No default controller available"),
            Err(BtError::NoController)
        ));
    }

    #[test]
    fn test_parse_devices() {
        let text = "Device AA:BB:CC:DD:EE:01 Headphones\nDevice Paired 11:22:33:44:55:66 Keyboard\nDevice Connected 66:55:44:33:22:11 Mouse\n";
        let devs = parse_devices(text);
        assert_eq!(devs.len(), 3);
        assert_eq!(devs[0].address, "AA:BB:CC:DD:EE:01");
        assert_eq!(devs[0].name, "Headphones");
        assert_eq!(devs[0].category, "Device");
        assert_eq!(devs[1].category, "Paired");
        assert_eq!(devs[1].name, "Keyboard");
        assert_eq!(devs[2].category, "Connected");
    }

    #[test]
    fn test_backend_missing() {
        std::env::set_var("SIGMAOS_BTCTL", "/nonexistent/bluetoothctl");
        let m = BluetoothManager::new();
        assert!(matches!(m.show(), Err(BtError::BackendNotFound)));
        std::env::remove_var("SIGMAOS_BTCTL");
    }
}
