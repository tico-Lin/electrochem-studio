use rust_xlsxwriter::{Format, Workbook};
use std::path::Path;

use crate::error::{ElectrochemError, Result};
use crate::export::atomic_write;
use crate::export::tabular::collect_export_columns;
use crate::ir::downsample::downsample_minmax_envelope_parallel;
use crate::ir::ElectrochemDataset;

const EXCEL_MAX_DATA_ROWS: usize = 1_000_000;

/// Export structured multi-sheet Excel `.xlsx` workbook (with >1M row smart protection),
/// optionally using OriginPro 3-row (`Long Name`, `Units`, `Comments`) header layout.
pub fn export_xlsx(
    ds: &ElectrochemDataset,
    target: &Path,
    origin_three_row: bool,
    analysis_module: Option<&str>,
    analysis_json: Option<&serde_json::Value>,
) -> Result<()> {
    let cols = collect_export_columns(ds);
    let n_rows = ds.row_count();

    atomic_write(target, |tmp| {
        let mut wb = Workbook::new();
        let hdr_fmt = Format::new().set_bold();

        // 1. Summary sheet
        {
            let ws = wb.add_worksheet();
            ws.set_name("Summary").map_err(xlsx_err)?;
            ws.write_string_with_format(0, 0, "Parameter", &hdr_fmt).map_err(xlsx_err)?;
            ws.write_string_with_format(0, 1, "Value", &hdr_fmt).map_err(xlsx_err)?;

            let summary_rows: Vec<(&str, String)> = vec![
                ("Dataset Name", ds.name.clone()),
                ("Technique", ds.metadata.technique.as_str().to_string()),
                ("Instrument", ds.metadata.instrument.clone()),
                ("Source Format", ds.metadata.source_format.clone()),
                ("Total Rows", n_rows.to_string()),
                ("Segments", ds.segments.len().to_string()),
                ("Timestamp (ISO-8601)", ds.metadata.timestamp_iso8601.clone()),
                ("Source SHA-256", ds.metadata.source_sha256.clone()),
                (
                    "Active Mass (g)",
                    ds.metadata
                        .active_mass_g
                        .map_or("-".into(), |v| format!("{v:.6}")),
                ),
                (
                    "Electrode Area (cm2)",
                    ds.metadata
                        .electrode_area_cm2
                        .map_or("-".into(), |v| format!("{v:.6}")),
                ),
                (
                    "Scan Rate (V/s)",
                    ds.metadata
                        .scan_rate_v_s
                        .map_or("-".into(), |v| format!("{v:.6}")),
                ),
                (
                    "Excel Protection",
                    if n_rows > EXCEL_MAX_DATA_ROWS {
                        format!(
                            "Downsampled preview to {EXCEL_MAX_DATA_ROWS} rows for Excel compatibility (use .h5/.parquet for 100% full resolution)."
                        )
                    } else {
                        "100% Full Resolution".to_string()
                    },
                ),
            ];
            for (r, (k, v)) in summary_rows.iter().enumerate() {
                ws.write_string((r + 1) as u32, 0, *k).map_err(xlsx_err)?;
                ws.write_string((r + 1) as u32, 1, v).map_err(xlsx_err)?;
            }
        }

        // 2. Analysis_Metrics sheet (when analysis results are attached)
        if let (Some(module), Some(val)) = (analysis_module, analysis_json) {
            let ws = wb.add_worksheet();
            ws.set_name("Analysis_Metrics").map_err(xlsx_err)?;
            ws.write_string_with_format(0, 0, "Module", &hdr_fmt).map_err(xlsx_err)?;
            ws.write_string(0, 1, module).map_err(xlsx_err)?;
            ws.write_string_with_format(2, 0, "Metric Key", &hdr_fmt).map_err(xlsx_err)?;
            ws.write_string_with_format(2, 1, "Value", &hdr_fmt).map_err(xlsx_err)?;

            let mut row_cursor = 3u32;
            if let Some(obj) = val.as_object() {
                for (k, v) in obj {
                    if v.is_number() || v.is_string() || v.is_boolean() {
                        ws.write_string(row_cursor, 0, k).map_err(xlsx_err)?;
                        if let Some(f) = v.as_f64() {
                            ws.write_number(row_cursor, 1, f).map_err(xlsx_err)?;
                        } else {
                            ws.write_string(row_cursor, 1, v.to_string()).map_err(xlsx_err)?;
                        }
                        row_cursor += 1;
                    }
                }
            }
        }

        // 3. Metadata & Segments sheet
        {
            let ws = wb.add_worksheet();
            ws.set_name("Metadata").map_err(xlsx_err)?;
            ws.write_string_with_format(0, 0, "Key", &hdr_fmt).map_err(xlsx_err)?;
            ws.write_string_with_format(0, 1, "Value", &hdr_fmt).map_err(xlsx_err)?;
            for (idx, (k, v)) in ds.metadata.extra.iter().enumerate() {
                ws.write_string((idx + 1) as u32, 0, k).map_err(xlsx_err)?;
                ws.write_string((idx + 1) as u32, 1, v).map_err(xlsx_err)?;
            }
        }

        // 4. Raw_Data sheet (with >1M row smart protection)
        {
            let ws = wb.add_worksheet();
            ws.set_name("Raw_Data").map_err(xlsx_err)?;

            let start_row: u32 = if origin_three_row {
                for (c, (_, long_name, unit, _)) in cols.iter().enumerate() {
                    ws.write_string_with_format(0, c as u16, long_name, &hdr_fmt)
                        .map_err(xlsx_err)?;
                    ws.write_string(1, c as u16, unit).map_err(xlsx_err)?;
                    ws.write_string(2, c as u16, &ds.name).map_err(xlsx_err)?;
                }
                3
            } else {
                for (c, (name, _, _, _)) in cols.iter().enumerate() {
                    ws.write_string_with_format(0, c as u16, name, &hdr_fmt)
                        .map_err(xlsx_err)?;
                }
                1
            };

            if n_rows <= EXCEL_MAX_DATA_ROWS {
                for (c, (_, _, _, vals)) in cols.iter().enumerate() {
                    for (r, &v) in vals.iter().take(n_rows).enumerate() {
                        if v.is_finite() {
                            ws.write_number(start_row + r as u32, c as u16, v)
                                .map_err(xlsx_err)?;
                        }
                    }
                }
            } else {
                // Smart protection: preserve visual envelope within Excel row limits
                let idx_axis: Vec<f64> = (0..n_rows).map(|i| i as f64).collect();
                for (c, (_, _, _, vals)) in cols.iter().enumerate() {
                    let ds_series =
                        downsample_minmax_envelope_parallel(&idx_axis, vals, EXCEL_MAX_DATA_ROWS);
                    for (r, &v) in ds_series.y.iter().enumerate() {
                        if v.is_finite() {
                            ws.write_number(start_row + r as u32, c as u16, v)
                                .map_err(xlsx_err)?;
                        }
                    }
                }
            }
        }

        wb.save(tmp).map_err(xlsx_err)?;
        Ok(())
    })
}

fn xlsx_err(e: rust_xlsxwriter::XlsxError) -> ElectrochemError {
    ElectrochemError::Export {
        format: "xlsx".to_string(),
        message: e.to_string(),
    }
}
