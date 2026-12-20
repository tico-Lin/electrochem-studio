use arrow_array::{Array, Float32Array, Float64Array, Int32Array, Int64Array, UInt32Array, UInt64Array};
use hdf5_pure::{AttrValue, File as H5File, Group as H5Group};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use std::fs::File;
use std::path::Path;

use crate::error::{ElectrochemError, Result};
use crate::ingest::generic_text::{map_columns_into_dataset, CustomImportProfile};
use crate::ir::{sha256_file, ElectrochemDataset, SegmentIndex, SegmentPhase, Technique};

/// Read HDF5 (`.h5` / `.hdf5`) or NetCDF4 (HDF5-backed `.nc`) using 100% pure-Rust `hdf5-pure`.
/// Auto-detects FAIR flat schema (`/raw` + `/segments`), `/Data`, `Raw_Data/Traces`,
/// `01_Continuous_Raw_Data`, root datasets, or any user-specified HDF5 path.
pub fn read_hdf5_file(
    path: &Path,
    profile: Option<&CustomImportProfile>,
) -> Result<ElectrochemDataset> {
    let h5 = H5File::open(path).map_err(|e| ElectrochemError::Parse {
        format: "hdf5".to_string(),
        message: e.to_string(),
    })?;

    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset")
        .to_string();
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset.h5")
        .to_string();
    let mut ds = ElectrochemDataset::new(id, name);
    ds.source_path = Some(path.to_string_lossy().to_string());
    ds.metadata.source_format = "hdf5".to_string();
    ds.metadata.source_sha256 = sha256_file(path)?;

    // Read root attributes into FAIR PhysicalMetadata (ignoring any legacy _ZH duplicate suffixes)
    if let Ok(attrs) = h5.root().attrs() {
        for (k, v) in attrs {
            let val_str = attr_to_string(&v);
            match k.as_str() {
                "active_mass_g" => ds.metadata.active_mass_g = val_str.parse().ok(),
                "electrode_area_cm2" => ds.metadata.electrode_area_cm2 = val_str.parse().ok(),
                "reference_electrode" => ds.metadata.reference_electrode = Some(val_str),
                "ref_potential_vs_she_v" => {
                    ds.metadata.ref_potential_vs_she_v = val_str.parse().ok()
                }
                "electrolyte" => ds.metadata.electrolyte = Some(val_str),
                "scan_rate_v_s" => ds.metadata.scan_rate_v_s = val_str.parse().ok(),
                "applied_current_a" => ds.metadata.applied_current_a = val_str.parse().ok(),
                "uncompensated_r_ohm" => ds.metadata.uncompensated_r_ohm = val_str.parse().ok(),
                "temperature_k" => ds.metadata.temperature_k = val_str.parse().ok(),
                "technique" => ds.metadata.technique = Technique::detect_from_text(&val_str),
                "instrument" => ds.metadata.instrument = val_str,
                "timestamp_iso8601" => ds.metadata.timestamp_iso8601 = val_str,
                "comments" => ds.metadata.comments = Some(val_str),
                "OriginalMPTHeader" => ds.metadata.raw_header = Some(val_str),
                other if !other.ends_with("_ZH") => {
                    ds.metadata.extra.insert(other.to_string(), val_str);
                }
                _ => {}
            }
        }
    }

    // Candidate group priority: explicit user path -> FAIR `/raw` -> `/Data` -> `Raw_Data/Traces` -> `01_Continuous_Raw_Data` -> root
    let mut candidate_paths: Vec<String> = Vec::new();
    if let Some(custom) = profile.and_then(|p| p.hdf5_group_path.as_ref()) {
        candidate_paths.push(custom.trim_start_matches('/').to_string());
    }
    candidate_paths.extend([
        "raw".to_string(),
        "Data".to_string(),
        "Raw_Data/Traces".to_string(),
        "01_Continuous_Raw_Data".to_string(),
    ]);

    let mut chosen_group: Option<H5Group> = None;
    for gpath in &candidate_paths {
        if let Ok(grp) = h5.group(gpath) {
            if grp.datasets().is_ok_and(|d| !d.is_empty()) {
                chosen_group = Some(grp);
                break;
            }
        }
    }

    let group = chosen_group.unwrap_or_else(|| h5.root());
    let ds_names = group.datasets().map_err(|e| ElectrochemError::Parse {
        format: "hdf5".to_string(),
        message: e.to_string(),
    })?;

    if ds_names.is_empty() {
        return Err(ElectrochemError::Parse {
            format: "hdf5".to_string(),
            message: "No numeric datasets found in HDF5 container".to_string(),
        });
    }

    let mut headers = Vec::new();
    let mut cols = Vec::new();
    for dname in ds_names {
        if let Ok(dset) = group.dataset(&dname) {
            if let Ok(vals) = dset.read_f64() {
                let real_name = dname
                    .replace("_slash_", "/")
                    .replace("_bslash_", "\\");
                headers.push(real_name);
                cols.push(vals);
            }
        }
    }

    map_columns_into_dataset(&headers, cols, profile, &mut ds);

    // Load CSR `/segments` table if present
    if let Ok(seg_grp) = h5.group("segments") {
        let starts = seg_grp
            .dataset("start_idx")
            .and_then(|d| d.read::<u64>())
            .ok();
        let ends = seg_grp
            .dataset("end_idx")
            .and_then(|d| d.read::<u64>())
            .ok();
        let cycles = seg_grp
            .dataset("cycle_id")
            .and_then(|d| d.read::<u32>())
            .ok();
        let phases = seg_grp
            .dataset("phase")
            .and_then(|d| d.read::<u8>())
            .ok();
        let steps = seg_grp
            .dataset("step_id")
            .and_then(|d| d.read::<u32>())
            .ok();
        if let (Some(s), Some(e), Some(c), Some(p), Some(st)) = (starts, ends, cycles, phases, steps)
        {
            let m = s.len().min(e.len()).min(c.len()).min(p.len()).min(st.len());
            for i in 0..m {
                ds.segments.push(SegmentIndex {
                    start_idx: s[i] as usize,
                    end_idx: e[i] as usize,
                    cycle_id: c[i],
                    phase: SegmentPhase::from_u8(p[i]),
                    step_id: st[i],
                });
            }
        }
    }

    ds.ensure_segments();
    Ok(ds)
}

fn attr_to_string(v: &AttrValue) -> String {
    if let Some(s) = v.as_str() {
        s.to_string()
    } else if let Some(f) = v.as_f64() {
        f.to_string()
    } else if let Some(i) = v.as_i64() {
        i.to_string()
    } else if let Some(u) = v.as_u64() {
        u.to_string()
    } else {
        format!("{v:?}")
    }
}

/// Read Apache Parquet (`.parquet`) into canonical `ElectrochemDataset`.
pub fn read_parquet_file(path: &Path) -> Result<ElectrochemDataset> {
    let file = File::open(path)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file).map_err(|e| {
        ElectrochemError::Parse {
            format: "parquet".to_string(),
            message: e.to_string(),
        }
    })?;

    let schema = builder.schema().clone();
    let headers: Vec<String> = schema.fields().iter().map(|f| f.name().clone()).collect();
    let mut cols: Vec<Vec<f64>> = vec![Vec::new(); headers.len()];

    let reader = builder.build().map_err(|e| ElectrochemError::Parse {
        format: "parquet".to_string(),
        message: e.to_string(),
    })?;

    for batch_res in reader {
        let batch = batch_res.map_err(|e| ElectrochemError::Parse {
            format: "parquet".to_string(),
            message: e.to_string(),
        })?;
        for (c_idx, col_arr) in batch.columns().iter().enumerate() {
            append_arrow_col(col_arr.as_ref(), &mut cols[c_idx]);
        }
    }

    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset")
        .to_string();
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset.parquet")
        .to_string();
    let mut ds = ElectrochemDataset::new(id, name);
    ds.source_path = Some(path.to_string_lossy().to_string());
    ds.metadata.source_format = "parquet".to_string();
    ds.metadata.source_sha256 = sha256_file(path)?;

    map_columns_into_dataset(&headers, cols, None, &mut ds);
    ds.ensure_segments();
    Ok(ds)
}

fn append_arrow_col(arr: &dyn Array, dst: &mut Vec<f64>) {
    if let Some(a) = arr.as_any().downcast_ref::<Float64Array>() {
        for i in 0..a.len() {
            dst.push(if a.is_null(i) { f64::NAN } else { a.value(i) });
        }
    } else if let Some(a) = arr.as_any().downcast_ref::<Float32Array>() {
        for i in 0..a.len() {
            dst.push(if a.is_null(i) { f64::NAN } else { a.value(i) as f64 });
        }
    } else if let Some(a) = arr.as_any().downcast_ref::<Int64Array>() {
        for i in 0..a.len() {
            dst.push(if a.is_null(i) { f64::NAN } else { a.value(i) as f64 });
        }
    } else if let Some(a) = arr.as_any().downcast_ref::<Int32Array>() {
        for i in 0..a.len() {
            dst.push(if a.is_null(i) { f64::NAN } else { a.value(i) as f64 });
        }
    } else if let Some(a) = arr.as_any().downcast_ref::<UInt64Array>() {
        for i in 0..a.len() {
            dst.push(if a.is_null(i) { f64::NAN } else { a.value(i) as f64 });
        }
    } else if let Some(a) = arr.as_any().downcast_ref::<UInt32Array>() {
        for i in 0..a.len() {
            dst.push(if a.is_null(i) { f64::NAN } else { a.value(i) as f64 });
        }
    } else {
        for _ in 0..arr.len() {
            dst.push(f64::NAN);
        }
    }
}

/// Read NetCDF (`.nc`) — supports both NetCDF4 (HDF5 magic) and NetCDF3 classic (`CDF` magic).
pub fn read_netcdf_file(path: &Path) -> Result<ElectrochemDataset> {
    let mut f = File::open(path)?;
    let mut magic = [0u8; 8];
    let n = std::io::Read::read(&mut f, &mut magic)?;
    if n >= 8 && &magic[..8] == b"\x89HDF\r\n\x1a\n" {
        let mut ds = read_hdf5_file(path, None)?;
        ds.metadata.source_format = "netcdf4".to_string();
        return Ok(ds);
    }

    let mut nc = netcdf3::FileReader::open(path).map_err(|e| ElectrochemError::Parse {
        format: "netcdf3".to_string(),
        message: format!("{e:?}"),
    })?;
    let var_names: Vec<String> = nc
        .data_set()
        .get_vars()
        .iter()
        .map(|v| v.name().to_string())
        .collect();

    let mut headers = Vec::new();
    let mut cols = Vec::new();
    for vname in var_names {
        if let Ok(dvec) = nc.read_var(&vname) {
            let vals: Vec<f64> = match dvec {
                netcdf3::DataVector::F64(v) => v,
                netcdf3::DataVector::F32(v) => v.into_iter().map(f64::from).collect(),
                netcdf3::DataVector::I32(v) => v.into_iter().map(f64::from).collect(),
                netcdf3::DataVector::I16(v) => v.into_iter().map(f64::from).collect(),
                netcdf3::DataVector::I8(v) => v.into_iter().map(f64::from).collect(),
                netcdf3::DataVector::U8(v) => v.into_iter().map(f64::from).collect(),
            };
            headers.push(vname);
            cols.push(vals);
        }
    }

    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset")
        .to_string();
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset.nc")
        .to_string();
    let mut ds = ElectrochemDataset::new(id, name);
    ds.source_path = Some(path.to_string_lossy().to_string());
    ds.metadata.source_format = "netcdf3".to_string();
    ds.metadata.source_sha256 = sha256_file(path)?;

    map_columns_into_dataset(&headers, cols, None, &mut ds);
    ds.ensure_segments();
    Ok(ds)
}
