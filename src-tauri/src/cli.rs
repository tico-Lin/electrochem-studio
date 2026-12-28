use clap::{Parser, Subcommand, ValueEnum};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

use crate::analysis::{
    cv_kinetics::{auto_pick_peaks, run_dunns_method, run_kinetics_analysis, CvCurveInput, KineticsParams},
    eis::{fit_equivalent_circuit, run_drt, run_lin_kk},
    gcd_battery::{analyze_gcd, GcdParams, IrDropMode},
    lsv_tafel::{analyze_lsv_tafel, LsvTafelParams},
    transient::{analyze_ca_cp_ocv, analyze_gitt, CottrellParams, GittParams},
};
use crate::error::{ElectrochemError, Result};
use crate::export::{export_dataset, ExportFormat, ExportOptions, PublicationPreset};
use crate::ingest::generic_text::CustomImportProfile;
use crate::ingest::load_dataset;

#[derive(Debug, Parser)]
#[command(
    name = "electrochem-studio",
    version,
    about = "ElectroChem Studio — Universal Electrochemistry Desktop, Mobile & CLI Engine"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliFormat {
    Txt,
    Csv,
    Tsv,
    OriginTsv,
    OriginOpju,
    Mpt,
    Zview,
    H5,
    Parquet,
    Nc,
    Mat5,
    Mat73,
    Xlsx,
    OriginXlsx,
    Svg,
    Pdf,
    Eps,
    Png,
    Tiff,
    Html,
    Json,
    Yaml,
}

impl From<CliFormat> for ExportFormat {
    fn from(f: CliFormat) -> Self {
        match f {
            CliFormat::Txt => Self::Txt,
            CliFormat::Csv => Self::Csv,
            CliFormat::Tsv => Self::Tsv,
            CliFormat::OriginTsv => Self::OriginTsv,
            CliFormat::OriginOpju => Self::OriginOpjuScript,
            CliFormat::Mpt => Self::BioLogicMpt,
            CliFormat::Zview => Self::ZViewZ,
            CliFormat::H5 => Self::Hdf5Fair,
            CliFormat::Parquet => Self::Parquet,
            CliFormat::Nc => Self::NetCdf4,
            CliFormat::Mat5 => Self::MatlabV5,
            CliFormat::Mat73 => Self::MatlabV73,
            CliFormat::Xlsx => Self::ExcelXlsx,
            CliFormat::OriginXlsx => Self::OriginXlsx,
            CliFormat::Svg => Self::Svg,
            CliFormat::Pdf => Self::Pdf,
            CliFormat::Eps => Self::Eps,
            CliFormat::Png => Self::Png600,
            CliFormat::Tiff => Self::Tiff600,
            CliFormat::Html => Self::HtmlReport,
            CliFormat::Json => Self::FairJson,
            CliFormat::Yaml => Self::FairYaml,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliAnalysisModule {
    Cv,
    Gcd,
    Eis,
    Lsv,
    Gitt,
    Transient,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Launch the interactive Tauri v2 GUI (default when no subcommand is provided)
    Gui,
    /// Convert any supported electrochemistry file into a target export format
    Convert {
        /// Input measurement file path
        input: PathBuf,
        /// Output file path
        output: PathBuf,
        /// Target export format
        #[arg(short, long, value_enum)]
        format: CliFormat,
        /// Optional YAML/JSON custom import profile
        #[arg(long)]
        profile: Option<PathBuf>,
    },
    /// Run deterministic electrochemistry analysis and output JSON metrics/curves
    Analyze {
        /// One or more input measurement files
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Analysis module to execute
        #[arg(short, long, value_enum)]
        module: CliAnalysisModule,
        /// Optional output JSON file (defaults to stdout)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Active material mass in mg (overrides file metadata)
        #[arg(long)]
        mass_mg: Option<f64>,
        /// Electrode surface area in cm^2 (overrides file metadata)
        #[arg(long)]
        area_cm2: Option<f64>,
        /// Equivalent circuit preset or expression for EIS (e.g. "R0-p(Q1,R1-W1)")
        #[arg(long, default_value = "randles_cpe_warburg")]
        circuit: String,
        /// Uncompensated solution resistance Rs in Ohm for LSV iR compensation
        #[arg(long, default_value_t = 0.0)]
        rs_ohm: f64,
    },
    /// Parallel batch conversion/analysis over a directory of measurement files
    Batch {
        /// Input directory containing measurement files
        input_dir: PathBuf,
        /// Output directory for exported results
        output_dir: PathBuf,
        /// Target export format
        #[arg(short, long, value_enum, default_value = "h5")]
        format: CliFormat,
    },
}

fn load_profile_opt(path: Option<&Path>) -> Result<Option<CustomImportProfile>> {
    let Some(p) = path else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(p)?;
    if p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        Ok(Some(CustomImportProfile::from_json(&text)?))
    } else {
        Ok(Some(CustomImportProfile::from_yaml(&text)?))
    }
}

pub fn execute_cli_command(cmd: Commands) -> Result<()> {
    match cmd {
        Commands::Gui => Ok(()),
        Commands::Convert {
            input,
            output,
            format,
            profile,
        } => {
            let prof = load_profile_opt(profile.as_deref())?;
            let ds = load_dataset(&input, prof.as_ref())?;
            let opts = ExportOptions {
                format: format.into(),
                publication_preset: PublicationPreset::OriginClassic,
                ..Default::default()
            };
            export_dataset(&ds, &output, &opts)?;
            println!(
                "Converted {} ({} rows) -> {}",
                input.display(),
                ds.row_count(),
                output.display()
            );
            Ok(())
        }
        Commands::Analyze {
            inputs,
            module,
            output,
            mass_mg,
            area_cm2,
            circuit,
            rs_ohm,
        } => {
            let datasets: Vec<_> = inputs
                .iter()
                .map(|p| load_dataset(p, None))
                .collect::<Result<Vec<_>>>()?;
            let first = datasets.first().ok_or_else(|| {
                ElectrochemError::InvalidParameter("At least one input file required".into())
            })?;

            let json_val = match module {
                CliAnalysisModule::Cv => {
                    let curves: Vec<CvCurveInput> = datasets
                        .iter()
                        .enumerate()
                        .map(|(i, d)| CvCurveInput {
                            id: d.id.clone(),
                            scan_rate_v_s: d
                                .metadata
                                .scan_rate_v_s
                                .unwrap_or(0.01 * (i as f64 + 1.0)),
                            cycle_number: None,
                            potential_v: d.e_we_v.clone(),
                            current_a: d.current_a.clone(),
                        })
                        .collect();
                    let peaks = auto_pick_peaks(&curves, 0.1);
                    let dunn = if curves.len() >= 2 {
                        run_dunns_method(&curves, 200, 11).ok()
                    } else {
                        None
                    };
                    let kin = if !peaks.is_empty() {
                        run_kinetics_analysis(&peaks, &KineticsParams::default()).ok()
                    } else {
                        None
                    };
                    serde_json::json!({ "peaks": peaks, "dunn": dunn, "kinetics": kin })
                }
                CliAnalysisModule::Gcd => {
                    let params = GcdParams {
                        active_mass_g: mass_mg
                            .map(|m| m * 1e-3)
                            .or(first.metadata.active_mass_g)
                            .unwrap_or(1e-3),
                        electrode_area_cm2: area_cm2
                            .or(first.metadata.electrode_area_cm2)
                            .unwrap_or(1.0),
                        applied_current_a: first.metadata.applied_current_a,
                        ir_drop_mode: IrDropMode::Auto,
                        ..Default::default()
                    };
                    serde_json::to_value(analyze_gcd(first, &params)?)
                        .map_err(|e| ElectrochemError::Serialization(e.to_string()))?
                }
                CliAnalysisModule::Eis => {
                    let freq = first.freq_hz.as_deref().unwrap_or(&[]);
                    let zr = first.z_re_ohm.as_deref().unwrap_or(&[]);
                    let zi = first.z_im_ohm.as_deref().unwrap_or(&[]);
                    let kk = run_lin_kk(freq, zr, zi, None, 1e-6)?;
                    let fit = fit_equivalent_circuit(&circuit, freq, zr, zi, None)?;
                    let drt = run_drt(freq, zr, zi, 60, 1e-2)?;
                    serde_json::json!({ "lin_kk": kk, "circuit_fit": fit, "drt": drt })
                }
                CliAnalysisModule::Lsv => {
                    let params = LsvTafelParams {
                        electrode_area_cm2: area_cm2
                            .or(first.metadata.electrode_area_cm2)
                            .unwrap_or(1.0),
                        uncompensated_r_ohm: if rs_ohm > 0.0 {
                            rs_ohm
                        } else {
                            first.metadata.uncompensated_r_ohm.unwrap_or(0.0)
                        },
                        ..Default::default()
                    };
                    serde_json::to_value(analyze_lsv_tafel(first, &params)?)
                        .map_err(|e| ElectrochemError::Serialization(e.to_string()))?
                }
                CliAnalysisModule::Gitt => {
                    let params = GittParams {
                        active_mass_g: mass_mg
                            .map(|m| m * 1e-3)
                            .or(first.metadata.active_mass_g)
                            .unwrap_or(5e-3),
                        electrode_area_cm2: area_cm2
                            .or(first.metadata.electrode_area_cm2)
                            .unwrap_or(1.0),
                        ..Default::default()
                    };
                    serde_json::to_value(analyze_gitt(first, &params)?)
                        .map_err(|e| ElectrochemError::Serialization(e.to_string()))?
                }
                CliAnalysisModule::Transient => {
                    let params = CottrellParams {
                        electrode_area_cm2: area_cm2
                            .or(first.metadata.electrode_area_cm2)
                            .unwrap_or(1.0),
                        ..Default::default()
                    };
                    serde_json::to_value(analyze_ca_cp_ocv(first, &params)?)
                        .map_err(|e| ElectrochemError::Serialization(e.to_string()))?
                }
            };

            let pretty = serde_json::to_string_pretty(&json_val)
                .map_err(|e| ElectrochemError::Serialization(e.to_string()))?;
            if let Some(out_path) = output {
                crate::export::atomic_write(&out_path, |tmp| {
                    std::fs::write(tmp, pretty.as_bytes())?;
                    Ok(())
                })?;
                println!("Analysis written to {}", out_path.display());
            } else {
                println!("{pretty}");
            }
            Ok(())
        }
        Commands::Batch {
            input_dir,
            output_dir,
            format,
        } => {
            std::fs::create_dir_all(&output_dir)?;
            let files: Vec<PathBuf> = std::fs::read_dir(&input_dir)?
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| p.is_file())
                .collect();

            let ext = match format {
                CliFormat::H5 => "h5",
                CliFormat::Parquet => "parquet",
                CliFormat::Csv => "csv",
                CliFormat::Tsv | CliFormat::OriginTsv => "tsv",
                CliFormat::Mpt => "mpt",
                CliFormat::Xlsx | CliFormat::OriginXlsx => "xlsx",
                CliFormat::Svg => "svg",
                CliFormat::Pdf => "pdf",
                CliFormat::Json => "json",
                CliFormat::Yaml => "yaml",
                _ => "txt",
            };

            let opts = ExportOptions {
                format: format.into(),
                ..Default::default()
            };

            let results: Vec<(PathBuf, Result<usize>)> = files
                .par_iter()
                .map(|path| {
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("output");
                    let out_path = output_dir.join(format!("{stem}.{ext}"));
                    let res = load_dataset(path, None).and_then(|ds| {
                        let rows = ds.row_count();
                        export_dataset(&ds, &out_path, &opts)?;
                        Ok(rows)
                    });
                    (path.clone(), res)
                })
                .collect();

            let mut ok_count = 0usize;
            for (path, res) in results {
                match res {
                    Ok(rows) => {
                        ok_count += 1;
                        println!("OK: {} ({rows} rows)", path.display());
                    }
                    Err(e) => eprintln!("SKIP {}: {e}", path.display()),
                }
            }
            println!("Batch completed: {ok_count} files exported to {}", output_dir.display());
            Ok(())
        }
    }
}
