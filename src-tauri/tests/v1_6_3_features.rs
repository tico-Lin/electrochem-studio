use std::fs;
use std::path::Path;

use electrochem_studio_lib::instrument::biologic_bridge::{
    filter_plugged_channel_serials, POWERSHELL_UTF8_PREFIX,
};

#[test]
fn filter_plugged_channel_serials_handles_sp50e_16slot_array_and_virtual_potentiostat() {
    // Online SP-50e returning a 16-slot ModuleSNArray with only slot 0 populated -> exactly 1 channel.
    let mut sp50_16 = [0i32; 16];
    sp50_16[0] = 9001;
    assert_eq!(
        filter_plugged_channel_serials(4201, &sp50_16),
        vec![(0u32, Some("9001".to_string()))]
    );

    // Online multi-channel VMP-300 returning sparse slots -> preserves real 0-based hardware indices.
    assert_eq!(
        filter_plugged_channel_serials(1001, &[2001, 0, 2003, 0]),
        vec![
            (0u32, Some("2001".to_string())),
            (2u32, Some("2003".to_string())),
        ]
    );

    // Online single-element array.
    assert_eq!(
        filter_plugged_channel_serials(4201, &[9001]),
        vec![(0u32, Some("9001".to_string()))]
    );

    // Offline / EC-Lab virtual potentiostat (device_serial == 0, all channel S/Ns == 0).
    assert_eq!(
        filter_plugged_channel_serials(0, &[0, 0]),
        vec![(0u32, None), (1u32, None)]
    );

    // Empty array returns empty vec.
    assert!(filter_plugged_channel_serials(4201, &[]).is_empty());
}

#[test]
fn powershell_utf8_encoding_prefix_present_and_no_powershell_com_calls_remain() {
    assert!(POWERSHELL_UTF8_PREFIX.contains("[Console]::OutputEncoding = [System.Text.Encoding]::UTF8"));
    assert!(POWERSHELL_UTF8_PREFIX.contains("$OutputEncoding = [System.Text.Encoding]::UTF8"));

    let bio = fs::read_to_string("src/instrument/biologic_bridge.rs").unwrap_or_default();
    assert!(
        !bio.contains("New-Object -ComObject"),
        "biologic_bridge.rs must not invoke COM via PowerShell late-binding"
    );
    assert!(
        !bio.contains("GetActiveObject"),
        "biologic_bridge.rs must not invoke GetActiveObject via PowerShell"
    );
    assert!(
        bio.contains("LoadTypeLibEx") && bio.contains("ITypeInfo") && bio.contains("COINIT_APARTMENTTHREADED"),
        "biologic_bridge.rs must use native Rust Windows COM (STA + LoadTypeLibEx + ITypeInfo::Invoke)"
    );
    assert!(
        bio.matches("POWERSHELL_UTF8_PREFIX").count() >= 3,
        "Retained PowerShell helpers in biologic_bridge.rs must prepend POWERSHELL_UTF8_PREFIX"
    );

    let autolab = fs::read_to_string("src/instrument/autolab_bridge.rs").unwrap_or_default();
    assert!(
        autolab.matches("POWERSHELL_UTF8_PREFIX").count() >= 2,
        "Autolab Windows PowerShell helpers must prepend POWERSHELL_UTF8_PREFIX"
    );
}

#[test]
fn source_tree_has_zero_unwraps_v1_6_3() {
    fn walk(dir: &Path, hits: &mut Vec<String>) {
        if let Ok(rd) = fs::read_dir(dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk(&p, hits);
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let content = fs::read_to_string(&p).unwrap_or_default();
                    let code_part = content.split("#[cfg(test)]").next().unwrap_or(&content);
                    for (idx, line) in code_part.lines().enumerate() {
                        let trimmed = line.trim();
                        if trimmed.starts_with("//") {
                            continue;
                        }
                        if trimmed.contains(".unwrap()") {
                            hits.push(format!("{}:{}: {}", p.display(), idx + 1, trimmed));
                        }
                    }
                }
            }
        }
    }
    let mut hits = Vec::new();
    walk(Path::new("src"), &mut hits);
    assert!(
        hits.is_empty(),
        "Production Rust code must contain zero .unwrap() calls, found:\n{}",
        hits.join("\n")
    );
}
