use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::error::{ElectrochemError, Result};
use crate::export::atomic_write;
use crate::ir::ElectrochemDataset;

/// Collect canonical non-empty columns with `(name, origin_long_name, unit, values)`.
pub fn collect_export_columns(ds: &ElectrochemDataset) -> Vec<(String, String, String, Vec<f64>)> {
    let mut cols = Vec::new();
    if !ds.time_s.is_empty() {
        cols.push(("time_s".into(), "Time".into(), "s".into(), ds.time_s.clone()));
    }
    if !ds.e_we_v.is_empty() {
        cols.push(("e_we_v".into(), "Potential Ewe".into(), "V".into(), ds.e_we_v.clone()));
    }
    if let Some(ref v) = ds.e_ce_v {
        if !v.is_empty() {
            cols.push(("e_ce_v".into(), "Counter Potential Ece".into(), "V".into(), v.clone()));
        }
    }
    if !ds.current_a.is_empty() {
        cols.push(("current_a".into(), "Current".into(), "A".into(), ds.current_a.clone()));
    }
    if let Some(ref v) = ds.charge_c {
        if !v.is_empty() {
            cols.push(("charge_c".into(), "Charge".into(), "C".into(), v.clone()));
        }
    }
    if let Some(ref v) = ds.freq_hz {
        if !v.is_empty() {
            cols.push(("freq_hz".into(), "Frequency".into(), "Hz".into(), v.clone()));
        }
    }
    if let Some(ref v) = ds.z_re_ohm {
        if !v.is_empty() {
            cols.push(("z_re_ohm".into(), "Re(Z)".into(), "Ohm".into(), v.clone()));
        }
    }
    if let Some(ref v) = ds.z_im_ohm {
        if !v.is_empty() {
            cols.push(("z_im_ohm".into(), "Im(Z)".into(), "Ohm".into(), v.clone()));
        }
    }
    if let Some(ref v) = ds.r_we_ohm {
        if !v.is_empty() {
            cols.push(("r_we_ohm".into(), "Rwe".into(), "Ohm".into(), v.clone()));
        }
    }
    if let Some(ref v) = ds.temp_k {
        if !v.is_empty() {
            cols.push(("temp_k".into(), "Temperature".into(), "K".into(), v.clone()));
        }
    }
    for (k, v) in &ds.extra_columns {
        if !v.is_empty() {
            cols.push((k.clone(), k.clone(), "".into(), v.clone()));
        }
    }
    cols
}

fn format_num(val: f64, prec: usize) -> String {
    if !val.is_finite() {
        return "NaN".to_string();
    }
    if val == 0.0 {
        return "0".to_string();
    }
    let abs = val.abs();
    if !(1e-4..1e7).contains(&abs) {
        format!("{val:.prec$e}", prec = prec.saturating_sub(1).max(1))
    } else {
        format!("{val:.prec$}", prec = prec.min(12))
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

/// Pure tabular streaming export (`.txt`, `.csv`, `.tsv`).
pub fn export_tabular(
    ds: &ElectrochemDataset,
    target: &Path,
    sep: char,
    precision: usize,
) -> Result<()> {
    let cols = collect_export_columns(ds);
    let n_rows = ds.row_count();
    atomic_write(target, |tmp| {
        let mut w = BufWriter::with_capacity(128 * 1024, File::create(tmp)?);
        for (i, (name, _, _, _)) in cols.iter().enumerate() {
            if i > 0 {
                write!(w, "{sep}")?;
            }
            write!(w, "{name}")?;
        }
        writeln!(w)?;

        for r in 0..n_rows {
            for (i, (_, _, _, vals)) in cols.iter().enumerate() {
                if i > 0 {
                    write!(w, "{sep}")?;
                }
                let v = vals.get(r).copied().unwrap_or(f64::NAN);
                write!(w, "{}", format_num(v, precision))?;
            }
            writeln!(w)?;
        }
        w.flush()?;
        Ok(())
    })
}

/// OriginPro-ready 3-row header `.tsv` (`Long Name`, `Units`, `Comments`) so Origin auto-populates plot axes.
pub fn export_origin_tsv(ds: &ElectrochemDataset, target: &Path, precision: usize) -> Result<()> {
    let cols = collect_export_columns(ds);
    let n_rows = ds.row_count();
    let comment_tag = format!("{} | {}", ds.name, ds.metadata.technique.as_str());

    atomic_write(target, |tmp| {
        let mut w = BufWriter::with_capacity(128 * 1024, File::create(tmp)?);
        // Row 1: Long Name
        for (i, (_, long_name, _, _)) in cols.iter().enumerate() {
            if i > 0 {
                write!(w, "\t")?;
            }
            write!(w, "{long_name}")?;
        }
        writeln!(w)?;
        // Row 2: Units
        for (i, (_, _, unit, _)) in cols.iter().enumerate() {
            if i > 0 {
                write!(w, "\t")?;
            }
            write!(w, "{unit}")?;
        }
        writeln!(w)?;
        // Row 3: Comments
        for i in 0..cols.len() {
            if i > 0 {
                write!(w, "\t")?;
            }
            write!(w, "{comment_tag}")?;
        }
        writeln!(w)?;

        for r in 0..n_rows {
            for (i, (_, _, _, vals)) in cols.iter().enumerate() {
                if i > 0 {
                    write!(w, "\t")?;
                }
                let v = vals.get(r).copied().unwrap_or(f64::NAN);
                write!(w, "{}", format_num(v, precision))?;
            }
            writeln!(w)?;
        }
        w.flush()?;
        Ok(())
    })
}

/// Generate a Windows OriginPro Python/COM automation script that imports a 3-row TSV into `.opju`.
pub fn export_origin_opju_script(ds: &ElectrochemDataset, target: &Path) -> Result<()> {
    let tsv_sibling = target.with_extension("tsv");
    export_origin_tsv(ds, &tsv_sibling, 9)?;

    let script = format!(
        r#"# ElectroChem Studio — OriginPro (.opju) Automation Script (Windows)
# Run with OriginPro's embedded Python (`originpro`) to build a styled .opju project.
import os
import originpro as op

op.new()
wks = op.new_sheet('w', lname={name:?})
wks.from_file({tsv:?}, keep_DC=False)
wks.set_label(0, 'Long Name')
wks.set_label(1, 'Units')
wks.set_label(2, 'Comments')

graph = op.new_graph(template='line')
layer = graph[0]
layer.add_plot(wks, coly=1, colx=0, type='line')
layer.rescale()

out_opju = os.path.splitext({tsv:?})[0] + '.opju'
op.save(out_opju)
print('Saved OriginPro project:', out_opju)
"#,
        name = ds.name,
        tsv = tsv_sibling.to_string_lossy()
    );

    atomic_write(target, |tmp| {
        let mut w = BufWriter::new(File::create(tmp)?);
        w.write_all(script.as_bytes())?;
        w.flush()?;
        Ok(())
    })
}

/// BioLogic EC-Lab `.mpt` exporter with reconstructed ASCII header and exact auto-computed `Nb header lines`.
pub fn export_biologic_mpt(ds: &ElectrochemDataset, target: &Path, precision: usize) -> Result<()> {
    // Build canonical EC-Lab column names & units (mA for current, -Im(Z) for EIS)
    let mut mpt_cols: Vec<(String, Vec<f64>)> = Vec::new();
    if !ds.time_s.is_empty() {
        mpt_cols.push(("time/s".to_string(), ds.time_s.clone()));
    }
    if !ds.e_we_v.is_empty() {
        mpt_cols.push(("Ewe/V".to_string(), ds.e_we_v.clone()));
    }
    if let Some(ref ece) = ds.e_ce_v {
        if !ece.is_empty() {
            mpt_cols.push(("Ece/V".to_string(), ece.clone()));
        }
    }
    if !ds.current_a.is_empty() {
        mpt_cols.push((
            "I/mA".to_string(),
            ds.current_a.iter().map(|v| v * 1e3).collect(),
        ));
    }
    if let Some(ref q) = ds.charge_c {
        if !q.is_empty() {
            mpt_cols.push((
                "(Q-Qo)/mA.h".to_string(),
                q.iter().map(|v| v / 3.6).collect(),
            ));
        }
    }
    if let Some(ref f) = ds.freq_hz {
        if !f.is_empty() {
            mpt_cols.push(("freq/Hz".to_string(), f.clone()));
        }
    }
    if let Some(ref zr) = ds.z_re_ohm {
        if !zr.is_empty() {
            mpt_cols.push(("Re(Z)/Ohm".to_string(), zr.clone()));
        }
    }
    if let Some(ref zi) = ds.z_im_ohm {
        if !zi.is_empty() {
            mpt_cols.push(("-Im(Z)/Ohm".to_string(), zi.iter().map(|v| -*v).collect()));
        }
    }
    if let Some(ref rwe) = ds.r_we_ohm {
        if !rwe.is_empty() {
            mpt_cols.push(("Rwe/Ohm".to_string(), rwe.clone()));
        }
    }
    if let Some(ref tk) = ds.temp_k {
        if !tk.is_empty() {
            mpt_cols.push(("Temp/C".to_string(), tk.iter().map(|v| v - 273.15).collect()));
        }
    }

    let mut body: Vec<String> = vec![
        "EC-Lab for windows v11.61 (software) — Exported by ElectroChem Studio".to_string(),
        String::new(),
        format!("Technique : {}", ds.metadata.technique.as_str()),
        format!("Instrument : {}", ds.metadata.instrument),
        format!("Acquisition started on : {}", ds.metadata.timestamp_iso8601),
    ];
    if let Some(m) = ds.metadata.active_mass_g {
        body.push(format!("Characteristic mass : {m:.6} g"));
    }
    if let Some(a) = ds.metadata.electrode_area_cm2 {
        body.push(format!("Electrode surface area : {a:.6} cm2"));
    }
    if let Some(sr) = ds.metadata.scan_rate_v_s {
        body.push(format!("dE/dt : {:.6} mV/s", sr * 1e3));
    }
    if let Some(ref re) = ds.metadata.reference_electrode {
        body.push(format!("Reference electrode : {re}"));
    }
    if let Some(ref el) = ds.metadata.electrolyte {
        body.push(format!("Electrolyte : {el}"));
    }
    if let Some(ref c) = ds.metadata.comments {
        body.push(format!("Comments : {c}"));
    }

    // Header lines:
    // Line 1: EC-Lab ASCII FILE
    // Line 2: Nb header lines : N
    // Line 3: (blank)
    // Lines 4..(4+body.len()-1): body
    // Line (4+body.len()): (blank)
    // Line (5+body.len()): column header line -> total header lines = body.len() + 5
    let nb_header_lines = body.len() + 5;
    let n_rows = ds.row_count();

    atomic_write(target, |tmp| {
        let mut w = BufWriter::with_capacity(128 * 1024, File::create(tmp)?);
        writeln!(w, "EC-Lab ASCII FILE")?;
        writeln!(w, "Nb header lines : {nb_header_lines}")?;
        writeln!(w)?;
        for line in &body {
            writeln!(w, "{line}")?;
        }
        writeln!(w)?;

        for (i, (cname, _)) in mpt_cols.iter().enumerate() {
            if i > 0 {
                write!(w, "\t")?;
            }
            write!(w, "{cname}")?;
        }
        writeln!(w)?;

        for r in 0..n_rows {
            for (i, (_, vals)) in mpt_cols.iter().enumerate() {
                if i > 0 {
                    write!(w, "\t")?;
                }
                let v = vals.get(r).copied().unwrap_or(f64::NAN);
                write!(w, "{}", format_num(v, precision))?;
            }
            writeln!(w)?;
        }
        w.flush()?;
        Ok(())
    })
}

/// Scribner ZView / ZSimpWin `.z` / `.z60` exporter for EIS datasets.
pub fn export_zview(ds: &ElectrochemDataset, target: &Path) -> Result<()> {
    let (Some(freq), Some(zr), Some(zi)) = (&ds.freq_hz, &ds.z_re_ohm, &ds.z_im_ohm) else {
        return Err(ElectrochemError::Export {
            format: "zview".to_string(),
            message: "Dataset does not contain EIS (freq_hz, z_re_ohm, z_im_ohm) columns.".to_string(),
        });
    };
    let n = freq.len().min(zr.len()).min(zi.len());
    atomic_write(target, |tmp| {
        let mut w = BufWriter::new(File::create(tmp)?);
        writeln!(w, "ZPlot2 Data File: Version 3.5")?;
        writeln!(w, "Modified Data: ElectroChem Studio")?;
        writeln!(w, "Dataset: {}", ds.name)?;
        writeln!(w, "End Comments")?;
        writeln!(w, "  Freq(Hz)\tAmpl\tBias\tTime(Sec)\tZ'(a)\tZ''(b)\tGD\tErr\tRange")?;
        for k in 0..n {
            let t = ds.time_s.get(k).copied().unwrap_or(k as f64);
            writeln!(
                w,
                "  {:.8e}\t0.010000\t0.000000\t{:.6}\t{:.8e}\t{:.8e}\t0\t0\t0",
                freq[k], t, zr[k], zi[k]
            )?;
        }
        w.flush()?;
        Ok(())
    })
}
