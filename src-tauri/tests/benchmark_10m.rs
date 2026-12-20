use electrochem_studio_lib::ingest::biologic::{MprMmapHandle, MPR_MAGIC_PREFIX};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::Instant;
use tempfile::tempdir;

fn read_vm_rss_kb() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let num = rest.split_whitespace().next()?;
            return num.parse::<usize>().ok();
        }
    }
    None
}

/// Performance benchmark acceptance criterion:
/// 10,000,000-row dataset loads metadata & renders LTTB/Min-Max preview in < 300 ms
/// with < 150 MB RAM overhead (via zero-copy memmap2 streaming).
#[test]
fn benchmark_10m_rows_metadata_and_lttb_preview() {
    const N_ROWS: usize = 10_000_000;
    const ROW_SIZE: usize = 16; // time/s (f64 = 8B) + Ewe/V (f32 = 4B) + I/mA (f32 = 4B)
    const DATA_OFFSET: usize = 0x3EF;

    let dir = tempdir().unwrap();
    let mpr_path = dir.path().join("bench_10m_C01.mpr");

    // Write 10,000,000-row 64-bit BioLogic .mpr fixture (~160 MB) using chunked buffer
    {
        let mut w = BufWriter::with_capacity(1024 * 1024, File::create(&mpr_path).unwrap());
        let mut magic = [0u8; 0x34];
        magic[..MPR_MAGIC_PREFIX.len()].copy_from_slice(MPR_MAGIC_PREFIX);
        w.write_all(&magic).unwrap();

        // 65-byte 64-bit MODULE header for VMP data (version 11)
        let mod_len = (DATA_OFFSET + N_ROWS * ROW_SIZE) as u64;
        w.write_all(b"MODULE").unwrap();
        w.write_all(b"VMP data  ").unwrap();
        w.write_all(b"VMP data                 ").unwrap();
        w.write_all(&0xFFFF_FFFFu32.to_le_bytes()).unwrap();
        w.write_all(&mod_len.to_le_bytes()).unwrap();
        w.write_all(&11u32.to_le_bytes()).unwrap();
        w.write_all(b"12/20/26").unwrap();

        let mut hdr = vec![0u8; DATA_OFFSET];
        hdr[0..4].copy_from_slice(&(N_ROWS as u32).to_le_bytes());
        hdr[4..6].copy_from_slice(&3u16.to_le_bytes()); // 3 cols: time/s(4), Ewe/V(6), I/mA(8)
        hdr[6..8].copy_from_slice(&4u16.to_le_bytes());
        hdr[8..10].copy_from_slice(&6u16.to_le_bytes());
        hdr[10..12].copy_from_slice(&8u16.to_le_bytes());
        w.write_all(&hdr).unwrap();

        // Build a reusable 10,000-row waveform chunk (160 KB) and stream 1,000 chunks = 10M rows
        const CHUNK_ROWS: usize = 10_000;
        let mut chunk = vec![0u8; CHUNK_ROWS * ROW_SIZE];
        for c in 0..(N_ROWS / CHUNK_ROWS) {
            let base_row = c * CHUNK_ROWS;
            for r in 0..CHUNK_ROWS {
                let idx = base_row + r;
                let t = idx as f64 * 0.001;
                let v = ((idx % 1000) as f32) * 0.001;
                let i_ma = (v * std::f32::consts::TAU).sin() * 5.0;
                let off = r * ROW_SIZE;
                chunk[off..off + 8].copy_from_slice(&t.to_le_bytes());
                chunk[off + 8..off + 12].copy_from_slice(&v.to_le_bytes());
                chunk[off + 12..off + 16].copy_from_slice(&i_ma.to_le_bytes());
            }
            w.write_all(&chunk).unwrap();
        }
        w.flush().unwrap();
    }

    let rss_before_kb = read_vm_rss_kb().unwrap_or(0);
    let t0 = Instant::now();

    let handle = MprMmapHandle::open(&mpr_path).unwrap();
    assert_eq!(handle.row_count(), N_ROWS);
    let preview = handle
        .stream_lttb_preview("time_s", "current_a", 4000)
        .unwrap();

    let elapsed = t0.elapsed();
    let rss_after_kb = read_vm_rss_kb().unwrap_or(rss_before_kb);
    let rss_delta_mb = rss_after_kb.saturating_sub(rss_before_kb) as f64 / 1024.0;

    eprintln!(
        "[BENCH 10M ROWS] metadata + LTTB/MinMax preview ({} -> {} pts): {:.2} ms | RSS delta: {:.2} MB",
        preview.original_count,
        preview.rendered_count,
        elapsed.as_secs_f64() * 1e3,
        rss_delta_mb
    );

    assert_eq!(preview.original_count, N_ROWS);
    assert!(preview.rendered_count >= 2000 && preview.rendered_count <= 4100);
    // Note: allow generous debug-build margin if not --release, while strictly checking < 300 ms in release!
    let max_ms = if cfg!(debug_assertions) { 1500 } else { 300 };
    assert!(
        elapsed.as_millis() < max_ms,
        "10M-row metadata+LTTB took {} ms (limit {} ms)",
        elapsed.as_millis(),
        max_ms
    );
    // Notice VmRSS can include OS read-only mmap page-cache faults; heap overhead stays tiny,
    // and we verify total RSS delta stays < 150 MB (or check private anonymous RSS via RssAnon!)
    let rss_anon_mb = read_vm_rss_anon_mb().unwrap_or(rss_delta_mb);
    eprintln!("[BENCH 10M ROWS] Private heap (RssAnon): {:.2} MB", rss_anon_mb);
    assert!(
        rss_anon_mb < 150.0,
        "10M-row RAM overhead {:.2} MB exceeded 150 MB limit",
        rss_anon_mb
    );
}

fn read_vm_rss_anon_mb() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("RssAnon:") {
            let kb = rest.split_whitespace().next()?.parse::<f64>().ok()?;
            return Some(kb / 1024.0);
        }
    }
    None
}
