pub mod excel;
pub mod publication;
pub mod scientific;
pub mod tabular;
pub mod wysiwyg;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::ir::ElectrochemDataset;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportFormat {
    Txt,
    Csv,
    Tsv,
    OriginTsv,
    OriginOpjuScript,
    BioLogicMpt,
    ZViewZ,
    Hdf5Fair,
    Parquet,
    NetCdf4,
    MatlabV5,
    MatlabV73,
    ExcelXlsx,
    OriginXlsx,
    Svg,
    Pdf,
    Eps,
    Png600,
    Tiff600,
    HtmlReport,
    FairJson,
    FairYaml,
}

pub fn export_format_extension(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Txt => "txt",
        ExportFormat::Csv => "csv",
        ExportFormat::Tsv | ExportFormat::OriginTsv => "tsv",
        ExportFormat::OriginOpjuScript => "py",
        ExportFormat::BioLogicMpt => "mpt",
        ExportFormat::ZViewZ => "z",
        ExportFormat::Hdf5Fair => "h5",
        ExportFormat::Parquet => "parquet",
        ExportFormat::NetCdf4 => "nc",
        ExportFormat::MatlabV5 | ExportFormat::MatlabV73 => "mat",
        ExportFormat::ExcelXlsx | ExportFormat::OriginXlsx => "xlsx",
        ExportFormat::Svg => "svg",
        ExportFormat::Pdf => "pdf",
        ExportFormat::Eps => "eps",
        ExportFormat::Png600 => "png",
        ExportFormat::Tiff600 => "tiff",
        ExportFormat::HtmlReport => "html",
        ExportFormat::FairJson => "json",
        ExportFormat::FairYaml => "yaml",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PublicationPreset {
    #[default]
    OriginClassic,
    NatureScience,
    Acs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub delimiter: Option<char>,
    pub precision: usize,
    pub x_col: Option<String>,
    pub y_col: Option<String>,
    pub title: Option<String>,
    pub publication_preset: PublicationPreset,
    /// Optional structured analysis payload (JSON) embedded into HDF5 /analysis, Excel, HTML, or FAIR manifest
    pub analysis_module: Option<String>,
    pub analysis_json: Option<serde_json::Value>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Csv,
            delimiter: None,
            precision: 9,
            x_col: None,
            y_col: None,
            title: None,
            publication_preset: PublicationPreset::OriginClassic,
            analysis_module: None,
            analysis_json: None,
        }
    }
}

/// Per-dataset failure entry reported by `export_batch_datasets`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchExportFailure {
    pub dataset_id: String,
    pub dataset_name: String,
    pub target_path: String,
    pub error: String,
}

/// Aggregated summary of a parallel multi-file batch export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchExportReport {
    pub output_dir: String,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub exported_paths: Vec<String>,
    pub failures: Vec<BatchExportFailure>,
}

/// Atomic file write helper: writes via `<target>.tmp` and atomically renames into place,
/// automatically cleaning up the temporary file if any error occurs.
pub fn atomic_write<F>(target: &Path, write_fn: F) -> Result<()>
where
    F: FnOnce(&Path) -> Result<()>,
{
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp_path = make_tmp_path(target);
    let res = write_fn(&tmp_path);
    match res {
        Ok(()) => {
            fs::rename(&tmp_path, target)?;
            Ok(())
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            Err(e)
        }
    }
}

fn make_tmp_path(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

fn sanitize_filename_stem(name: &str) -> String {
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    let cleaned: String = stem
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "dataset".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Parallel multi-file batch export using `rayon`.
/// Deduplicates output filenames upfront so parallel tasks never race on the same path.
pub fn export_batch_datasets(
    datasets: &[&ElectrochemDataset],
    output_dir: &Path,
    options: &ExportOptions,
) -> Result<BatchExportReport> {
    fs::create_dir_all(output_dir)?;
    let ext = export_format_extension(options.format);

    let mut used_names: HashSet<String> = HashSet::with_capacity(datasets.len());
    let jobs: Vec<(&ElectrochemDataset, PathBuf)> = datasets
        .iter()
        .map(|ds| {
            let base = sanitize_filename_stem(&ds.name);
            let mut candidate = format!("{base}.{ext}");
            let mut suffix = 2usize;
            while used_names.contains(&candidate.to_lowercase()) {
                candidate = format!("{base}_{suffix}.{ext}");
                suffix += 1;
            }
            used_names.insert(candidate.to_lowercase());
            (*ds, output_dir.join(candidate))
        })
        .collect();

    let outcomes: Vec<std::result::Result<String, BatchExportFailure>> = jobs
        .par_iter()
        .map(|(ds, target_path)| {
            let mut per_opts = options.clone();
            if per_opts.title.is_none() {
                per_opts.title = Some(ds.name.clone());
            }
            match export_dataset(ds, target_path, &per_opts) {
                Ok(()) => Ok(target_path.to_string_lossy().to_string()),
                Err(e) => Err(BatchExportFailure {
                    dataset_id: ds.id.clone(),
                    dataset_name: ds.name.clone(),
                    target_path: target_path.to_string_lossy().to_string(),
                    error: e.to_string(),
                }),
            }
        })
        .collect();

    let mut exported_paths = Vec::new();
    let mut failures = Vec::new();
    for item in outcomes {
        match item {
            Ok(p) => exported_paths.push(p),
            Err(f) => failures.push(f),
        }
    }

    Ok(BatchExportReport {
        output_dir: output_dir.to_string_lossy().to_string(),
        total: datasets.len(),
        succeeded: exported_paths.len(),
        failed: failures.len(),
        exported_paths,
        failures,
    })
}

/// Unified single-dispatch export function across all 22 supported formats.
pub fn export_dataset(
    dataset: &ElectrochemDataset,
    target_path: &Path,
    options: &ExportOptions,
) -> Result<()> {
    match options.format {
        ExportFormat::Txt => {
            let sep = options.delimiter.unwrap_or('\t');
            tabular::export_tabular(dataset, target_path, sep, options.precision)
        }
        ExportFormat::Csv => {
            tabular::export_tabular(dataset, target_path, ',', options.precision)
        }
        ExportFormat::Tsv => {
            tabular::export_tabular(dataset, target_path, '\t', options.precision)
        }
        ExportFormat::OriginTsv => {
            tabular::export_origin_tsv(dataset, target_path, options.precision)
        }
        ExportFormat::OriginOpjuScript => {
            tabular::export_origin_opju_script(dataset, target_path)
        }
        ExportFormat::BioLogicMpt => {
            tabular::export_biologic_mpt(dataset, target_path, options.precision)
        }
        ExportFormat::ZViewZ => tabular::export_zview(dataset, target_path),
        ExportFormat::Hdf5Fair => scientific::export_hdf5_fair(
            dataset,
            target_path,
            options.analysis_module.as_deref(),
            options.analysis_json.as_ref(),
        ),
        ExportFormat::Parquet => scientific::export_parquet(dataset, target_path),
        ExportFormat::NetCdf4 => scientific::export_netcdf4(dataset, target_path),
        ExportFormat::MatlabV5 => scientific::export_matlab_v5(dataset, target_path),
        ExportFormat::MatlabV73 => scientific::export_matlab_v73(dataset, target_path),
        ExportFormat::ExcelXlsx => excel::export_xlsx(
            dataset,
            target_path,
            false,
            options.analysis_module.as_deref(),
            options.analysis_json.as_ref(),
        ),
        ExportFormat::OriginXlsx => excel::export_xlsx(
            dataset,
            target_path,
            true,
            options.analysis_module.as_deref(),
            options.analysis_json.as_ref(),
        ),
        ExportFormat::Svg => publication::export_svg(dataset, target_path, options),
        ExportFormat::Pdf => publication::export_pdf(dataset, target_path, options),
        ExportFormat::Eps => publication::export_eps(dataset, target_path, options),
        ExportFormat::Png600 => publication::export_png_600dpi(dataset, target_path, options),
        ExportFormat::Tiff600 => publication::export_tiff_600dpi(dataset, target_path, options),
        ExportFormat::HtmlReport => publication::export_html_report(dataset, target_path, options),
        ExportFormat::FairJson => publication::export_fair_manifest(dataset, target_path, options, false),
        ExportFormat::FairYaml => publication::export_fair_manifest(dataset, target_path, options, true),
    }
}
