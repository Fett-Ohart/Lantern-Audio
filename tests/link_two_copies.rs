// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Lantern Audio contributors
//! Two separate Lantern copies on this PC pair with a code and send the
//! demo sound to each other for one second, over real network packets.
//! The "type" copy gets the code wrong once first, as a person might.

use std::process::Command;

#[test]
fn two_copies_pair_and_send_sound_both_ways() {
    let bin = env!("CARGO_BIN_EXE_lantern-audio");
    let dir = std::env::temp_dir().join(format!("lantern-link-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let show = Command::new(bin).args(["link-pretend", "show"]).arg(&dir).spawn().unwrap();
    let typer = Command::new(bin).args(["link-pretend", "type"]).arg(&dir).spawn().unwrap();
    let a = show.wait_with_output().unwrap();
    let b = typer.wait_with_output().unwrap();
    assert!(a.status.success(), "the showing copy failed");
    assert!(b.status.success(), "the typing copy failed");
    for role in ["show", "type"] {
        let text = std::fs::read_to_string(dir.join(format!("{role}.json"))).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let heard = &v["heard"];
        let stats = &v["stats"];
        assert_eq!(heard["sent"], 200, "{role}: {v}");
        assert!(heard["exact"].as_u64().unwrap() >= 195, "{role} heard too little: {v}");
        assert_eq!(heard["changed"], 0, "{role}: {v}");
        assert_eq!(stats["lost"], 0, "{role}: {v}");
        assert!(stats["delayAvg"].as_f64().unwrap() < 30.0, "{role}: {v}");
        assert_eq!(v["refused"], 0, "{role}: {v}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
