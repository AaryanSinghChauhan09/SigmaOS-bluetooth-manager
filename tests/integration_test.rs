// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use sigmaos_bluetooth_manager::parse_show;

#[test]
fn parse_show_reads_controller_power_state() {
    // Arrange
    let out = "Controller AA:BB:CC:DD:EE:FF (public)\n\tName: sigmaos\n\tPowered: yes\n\tDiscoverable: no\n";

    // Act
    let state = parse_show(out).expect("parse show");

    // Assert
    assert!(state.powered);
    assert!(!state.discoverable);
}
