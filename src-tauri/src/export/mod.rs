pub mod excel;
pub mod publication;
pub mod scientific;
pub mod tabular;

use serde::{Deserialize, Serialize};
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
