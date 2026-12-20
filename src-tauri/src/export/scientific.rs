use arrow_array::{ArrayRef, Float64Array, RecordBatch};
use arrow_schema::{DataType, Field, Schema};
use hdf5_pure::{AttrValue, DeflateLevel, FileBuilder};
use parquet::arrow::ArrowWriter;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::Arc;

use crate::error::{ElectrochemError, Result};
use crate::export::atomic_write;
use crate::export::tabular::collect_export_columns;
use crate::ir::ElectrochemDataset;

/// Export FAIR Flat HDF5 (`.h5`):
/// - `/raw`: GZIP-compressed contiguous 1D columns in SI base units
/// - `/segments`: CSR topology index table (`start_idx`, `end_idx`, `cycle_id`, `phase`, `step_id`)
/// - `/analysis/<module>`: optional serialized metrics & fitted curves
/// - Root attributes: single-language canonical SI & FAIR provenance metadata (NO `_EN`/`_ZH` duplication, NO nested `Range_0001_1000` trees).
pub fn export_hdf5_fair(
    ds: &ElectrochemDataset,
    target: &Path,
    analysis_module: Option<&str>,
    analysis_json: Option<&serde_json::Value>,
) -> Result<()> {
    let cols = collect_export_columns(ds);

    atomic_write(target, |tmp| {
        let mut fb = FileBuilder::new();

        // Canonical root FAIR metadata attributes (single-language SI base units)
        fb.set_attr("schema_version", AttrValue::String("electrochem-studio-fair-1.0".into()));
        fb.set_attr("dataset_id", AttrValue::String(ds.id.clone()));
        fb.set_attr("dataset_name", AttrValue::String(ds.name.clone()));
        fb.set_attr("technique", AttrValue::String(ds.metadata.technique.as_str().into()));
        fb.set_attr("instrument", AttrValue::String(ds.metadata.instrument.clone()));
        fb.set_attr("source_format", AttrValue::String(ds.metadata.source_format.clone()));
        fb.set_attr("source_sha256", AttrValue::String(ds.metadata.source_sha256.clone()));
        fb.set_attr("timestamp_iso8601", AttrValue::String(ds.metadata.timestamp_iso8601.clone()));
        if let Some(v) = ds.metadata.active_mass_g {
            fb.set_attr("active_mass_g", AttrValue::F64(v));
        }
        if let Some(v) = ds.metadata.electrode_area_cm2 {
            fb.set_attr("electrode_area_cm2", AttrValue::F64(v));
        }
        if let Some(ref v) = ds.metadata.reference_electrode {
            fb.set_attr("reference_electrode", AttrValue::String(v.clone()));
        }
        if let Some(v) = ds.metadata.ref_potential_vs_she_v {
            fb.set_attr("ref_potential_vs_she_v", AttrValue::F64(v));
        }
        if let Some(ref v) = ds.metadata.electrolyte {
            fb.set_attr("electrolyte", AttrValue::String(v.clone()));
        }
        if let Some(v) = ds.metadata.scan_rate_v_s {
            fb.set_attr("scan_rate_v_s", AttrValue::F64(v));
        }
        if let Some(v) = ds.metadata.applied_current_a {
            fb.set_attr("applied_current_a", AttrValue::F64(v));
        }
        if let Some(v) = ds.metadata.uncompensated_r_ohm {
            fb.set_attr("uncompensated_r_ohm", AttrValue::F64(v));
        }
        if let Some(v) = ds.metadata.temperature_k {
            fb.set_attr("temperature_k", AttrValue::F64(v));
        }
        if let Some(ref c) = ds.metadata.comments {
            fb.set_attr("comments", AttrValue::String(c.clone()));
        }

        // `/raw` group with GZIP-compressed contiguous 1D arrays
        let mut raw_grp = fb.create_group("raw");
        for (name, long_name, unit, values) in &cols {
            let safe_name = name.replace('/', "_slash_").replace('\\', "_bslash_");
            let dset = raw_grp.create_dataset(&safe_name);
            dset.with_f64_data(values);
            if values.len() >= 16 {
                let chunk = (values.len() as u64).min(65_536);
                dset.with_chunks(&[chunk]).with_deflate(DeflateLevel::Four);
            }
            dset.set_attr("long_name", AttrValue::String(long_name.clone()));
            if !unit.is_empty() {
                dset.set_attr("units", AttrValue::String(unit.clone()));
            }
        }
        fb.add_group(raw_grp.finish());

        // `/segments` group (CSR index table)
        if !ds.segments.is_empty() {
            let starts: Vec<u64> = ds.segments.iter().map(|s| s.start_idx as u64).collect();
            let ends: Vec<u64> = ds.segments.iter().map(|s| s.end_idx as u64).collect();
            let cycles: Vec<u32> = ds.segments.iter().map(|s| s.cycle_id).collect();
            let phases: Vec<u8> = ds.segments.iter().map(|s| s.phase.as_u8()).collect();
            let steps: Vec<u32> = ds.segments.iter().map(|s| s.step_id).collect();

            let mut seg_grp = fb.create_group("segments");
            seg_grp.create_dataset("start_idx").with_data(&starts);
            seg_grp.create_dataset("end_idx").with_data(&ends);
            seg_grp.create_dataset("cycle_id").with_data(&cycles);
            seg_grp.create_dataset("phase").with_data(&phases);
            seg_grp.create_dataset("step_id").with_data(&steps);
            fb.add_group(seg_grp.finish());
        }

        // `/analysis/<module>` optional metrics & fitted curves
        if let (Some(module_name), Some(val)) = (analysis_module, analysis_json) {
            let mut analysis_grp = fb.create_group("analysis");
            let mut mod_grp = analysis_grp.create_group(module_name);
            let json_str = serde_json::to_string(val).unwrap_or_default();
            mod_grp.set_attr("result_json", AttrValue::String(json_str));
            // Also materialize top-level numeric arrays inside `/analysis/<module>`
            if let Some(obj) = val.as_object() {
                for (k, v) in obj {
                    if let Some(arr) = v.as_array() {
                        let nums: Vec<f64> = arr.iter().filter_map(|x| x.as_f64()).collect();
                        if !nums.is_empty() && nums.len() == arr.len() {
                            mod_grp.create_dataset(k).with_f64_data(&nums);
                        }
                    } else if let Some(num) = v.as_f64() {
                        mod_grp.set_attr(k, AttrValue::F64(num));
                    }
                }
            }
            analysis_grp.add_group(mod_grp.finish());
            fb.add_group(analysis_grp.finish());
        }

        fb.write(tmp).map_err(|e| ElectrochemError::Export {
            format: "hdf5".to_string(),
            message: e.to_string(),
        })
    })
}

/// Export Apache Parquet (`.parquet`) with GZIP compression and streaming 64k-row batches.
pub fn export_parquet(ds: &ElectrochemDataset, target: &Path) -> Result<()> {
    let cols = collect_export_columns(ds);
    let n_rows = ds.row_count();
    if cols.is_empty() {
        return Err(ElectrochemError::Export {
            format: "parquet".to_string(),
            message: "Dataset has no numeric columns to export.".to_string(),
        });
    }

    let fields: Vec<Field> = cols
        .iter()
        .map(|(name, _, _, _)| Field::new(name, DataType::Float64, true))
        .collect();
    let schema = Arc::new(Schema::new(fields));

    atomic_write(target, |tmp| {
        let file = File::create(tmp)?;
        let props = WriterProperties::builder()
            .set_compression(Compression::GZIP(Default::default()))
            .build();
        let mut writer = ArrowWriter::try_new(file, schema.clone(), Some(props)).map_err(|e| {
            ElectrochemError::Export {
                format: "parquet".to_string(),
                message: e.to_string(),
            }
        })?;

        let chunk_size = 65_536usize;
        let mut start = 0usize;
        while start < n_rows || (n_rows == 0 && start == 0) {
            let end = (start + chunk_size).min(n_rows);
            let arrays: Vec<ArrayRef> = cols
                .iter()
                .map(|(_, _, _, vals)| {
                    let slice: Vec<f64> = (start..end)
                        .map(|r| vals.get(r).copied().unwrap_or(f64::NAN))
                        .collect();
                    Arc::new(Float64Array::from(slice)) as ArrayRef
                })
                .collect();
            let batch = RecordBatch::try_new(schema.clone(), arrays).map_err(|e| {
                ElectrochemError::Export {
                    format: "parquet".to_string(),
                    message: e.to_string(),
                }
            })?;
            writer.write(&batch).map_err(|e| ElectrochemError::Export {
                format: "parquet".to_string(),
                message: e.to_string(),
            })?;
            if n_rows == 0 {
                break;
            }
            start = end;
        }
        writer.close().map_err(|e| ElectrochemError::Export {
            format: "parquet".to_string(),
            message: e.to_string(),
        })?;
        Ok(())
    })
}

/// Export NetCDF4 (`.nc` — HDF5-backed CF-1.8 archive with root variables & global metadata).
pub fn export_netcdf4(ds: &ElectrochemDataset, target: &Path) -> Result<()> {
    let cols = collect_export_columns(ds);
    atomic_write(target, |tmp| {
        let mut fb = FileBuilder::new();
        fb.set_attr("Conventions", AttrValue::String("CF-1.8".into()));
        fb.set_attr("title", AttrValue::String(ds.name.clone()));
        fb.set_attr("technique", AttrValue::String(ds.metadata.technique.as_str().into()));
        fb.set_attr("instrument", AttrValue::String(ds.metadata.instrument.clone()));
        fb.set_attr("source_sha256", AttrValue::String(ds.metadata.source_sha256.clone()));
        fb.set_attr("timestamp_iso8601", AttrValue::String(ds.metadata.timestamp_iso8601.clone()));

        for (name, long_name, unit, vals) in &cols {
            let safe_name = name.replace(['/', ' '], "_");
            let dset = fb.create_dataset(&safe_name);
            dset.with_f64_data(vals);
            if vals.len() >= 16 {
                dset.with_chunks(&[(vals.len() as u64).min(65_536)])
                    .with_deflate(DeflateLevel::Four);
            }
            dset.set_attr("long_name", AttrValue::String(long_name.clone()));
            if !unit.is_empty() {
                dset.set_attr("units", AttrValue::String(unit.clone()));
            }
        }
        fb.write(tmp).map_err(|e| ElectrochemError::Export {
            format: "netcdf4".to_string(),
            message: e.to_string(),
        })
    })
}

/// Export MATLAB Level-5 binary `.mat` file (readable by MATLAB, Octave, and SciPy `loadmat`).
pub fn export_matlab_v5(ds: &ElectrochemDataset, target: &Path) -> Result<()> {
    let cols = collect_export_columns(ds);
    atomic_write(target, |tmp| {
        let mut w = BufWriter::new(File::create(tmp)?);

        // 128-byte MATLAB 5.0 MAT-file header
        let mut hdr = [b' '; 128];
        let desc = b"MATLAB 5.0 MAT-file, Platform: ElectroChem Studio, FAIR SI Export";
        hdr[..desc.len()].copy_from_slice(desc);
        // Subsystem data offset bytes 116..124 = 0
        hdr[116..124].fill(0);
        // Version 0x0100 (LE) + endian indicator 'I','M'
        hdr[124..126].copy_from_slice(&0x0100u16.to_le_bytes());
        hdr[126] = b'I';
        hdr[127] = b'M';
        w.write_all(&hdr)?;

        for (name, _, _, vals) in &cols {
            let mat_name = sanitize_matlab_ident(name);
            write_mat_v5_double_vector(&mut w, &mat_name, vals)?;
        }
        w.flush()?;
        Ok(())
    })
}

fn sanitize_matlab_ident(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() || !s.chars().next().unwrap().is_ascii_alphabetic() {
        s.insert_str(0, "var_");
    }
    s.truncate(63);
    s
}

fn write_mat_v5_double_vector<W: Write>(w: &mut W, name: &str, vals: &[f64]) -> Result<()> {
    const MI_INT8: u32 = 1;
    const MI_INT32: u32 = 5;
    const MI_UINT32: u32 = 6;
    const MI_DOUBLE: u32 = 9;
    const MI_MATRIX: u32 = 14;
    const MX_DOUBLE_CLASS: u32 = 6;

    let mut body = Vec::new();

    // 1. Array flags subelement (16 bytes)
    body.extend_from_slice(&MI_UINT32.to_le_bytes());
    body.extend_from_slice(&8u32.to_le_bytes());
    body.extend_from_slice(&MX_DOUBLE_CLASS.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());

    // 2. Dimensions array subelement [N, 1] (16 bytes)
    body.extend_from_slice(&MI_INT32.to_le_bytes());
    body.extend_from_slice(&8u32.to_le_bytes());
    body.extend_from_slice(&(vals.len() as i32).to_le_bytes());
    body.extend_from_slice(&1i32.to_le_bytes());

    // 3. Array name subelement (8-byte padded)
    let nb = name.as_bytes();
    body.extend_from_slice(&MI_INT8.to_le_bytes());
    body.extend_from_slice(&(nb.len() as u32).to_le_bytes());
    body.extend_from_slice(nb);
    let pad = (8 - (nb.len() % 8)) % 8;
    body.resize(body.len() + pad, 0);

    // 4. Real part double array
    let data_bytes = (vals.len() * 8) as u32;
    body.extend_from_slice(&MI_DOUBLE.to_le_bytes());
    body.extend_from_slice(&data_bytes.to_le_bytes());
    for &v in vals {
        body.extend_from_slice(&v.to_le_bytes());
    }

    // Outer miMATRIX tag
    w.write_all(&MI_MATRIX.to_le_bytes())?;
    w.write_all(&(body.len() as u32).to_le_bytes())?;
    w.write_all(&body)?;
    Ok(())
}

/// Export MATLAB v7.3 `.mat` (HDF5-backed MAT-file with root variables & MATLAB attributes).
pub fn export_matlab_v73(ds: &ElectrochemDataset, target: &Path) -> Result<()> {
    let cols = collect_export_columns(ds);
    atomic_write(target, |tmp| {
        let mut fb = FileBuilder::new();
        fb.set_attr("MATLAB_format", AttrValue::String("v7.3".into()));
        fb.set_attr("technique", AttrValue::String(ds.metadata.technique.as_str().into()));
        for (name, _, _, vals) in &cols {
            let mat_name = sanitize_matlab_ident(name);
            let dset = fb.create_dataset(&mat_name);
            dset.with_f64_data(vals);
            dset.set_attr("MATLAB_class", AttrValue::String("double".into()));
            if vals.len() >= 16 {
                dset.with_chunks(&[(vals.len() as u64).min(65_536)])
                    .with_deflate(DeflateLevel::Four);
            }
        }
        fb.write(tmp).map_err(|e| ElectrochemError::Export {
            format: "matlab_v73".to_string(),
            message: e.to_string(),
        })
    })
}
