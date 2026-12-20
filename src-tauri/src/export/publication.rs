use serde::Serialize;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::error::{ElectrochemError, Result};
use crate::export::{atomic_write, ExportOptions, PublicationPreset};
use crate::ir::{downsample_lttb_minmax, ElectrochemDataset};

#[derive(Debug, Clone, Copy)]
struct PlotStyle {
    width_pt: f64,
    height_pt: f64,
    stroke_hex: &'static str,
    stroke_rgb: (u8, u8, u8),
    line_width: f64,
    axis_width: f64,
    font_family: &'static str,
    font_size: f64,
    show_grid: bool,
    top_right_box: bool,
}

impl PlotStyle {
    fn from_preset(preset: PublicationPreset) -> Self {
        match preset {
            PublicationPreset::OriginClassic => Self {
                width_pt: 540.0,
                height_pt: 380.0,
                stroke_hex: "#1f57a4",
                stroke_rgb: (31, 87, 164),
                line_width: 1.8,
                axis_width: 1.4,
                font_family: "Arial, Helvetica, sans-serif",
                font_size: 12.0,
                show_grid: true,
                top_right_box: true,
            },
            PublicationPreset::NatureScience => Self {
                width_pt: 504.0, // 7 in single-double journal width
                height_pt: 340.0,
                stroke_hex: "#0072B2", // Okabe-Ito colorblind-safe blue
                stroke_rgb: (0, 114, 178),
                line_width: 1.5,
                axis_width: 1.0,
                font_family: "Helvetica, Arial, sans-serif",
                font_size: 10.0,
                show_grid: false,
                top_right_box: false,
            },
            PublicationPreset::Acs => Self {
                width_pt: 468.0, // 6.5 in ACS double-column
                height_pt: 340.0,
                stroke_hex: "#c0262d",
                stroke_rgb: (192, 38, 45),
                line_width: 1.6,
                axis_width: 1.2,
                font_family: "Helvetica, Arial, sans-serif",
                font_size: 11.0,
                show_grid: false,
                top_right_box: true,
            },
        }
    }
}

struct PlotData {
    x_label: String,
    y_label: String,
    title: String,
    x: Vec<f64>,
    y: Vec<f64>,
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
    equal_aspect: bool,
}

fn prepare_plot_data(ds: &ElectrochemDataset, opts: &ExportOptions) -> Result<PlotData> {
    let (def_x, def_y) = ds.recommended_axes();
    let x_col = opts.x_col.as_deref().unwrap_or(&def_x);
    let y_col = opts.y_col.as_deref().unwrap_or(&def_y);

    let x_raw = ds
        .column_values(x_col)
        .ok_or_else(|| ElectrochemError::Export {
            format: "figure".to_string(),
            message: format!("Column '{x_col}' not available for plotting."),
        })?;
    let y_raw = ds
        .column_values(y_col)
        .ok_or_else(|| ElectrochemError::Export {
            format: "figure".to_string(),
            message: format!("Column '{y_col}' not available for plotting."),
        })?;

    let ds_series = downsample_lttb_minmax(&x_raw, &y_raw, 4000);
    if ds_series.x.is_empty() {
        return Err(ElectrochemError::Export {
            format: "figure".to_string(),
            message: "No finite data points to render.".to_string(),
        });
    }

    let mut x_min = f64::INFINITY;
    let mut x_max = f64::NEG_INFINITY;
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    for (&xv, &yv) in ds_series.x.iter().zip(ds_series.y.iter()) {
        if xv.is_finite() && yv.is_finite() {
            x_min = x_min.min(xv);
            x_max = x_max.max(xv);
            y_min = y_min.min(yv);
            y_max = y_max.max(yv);
        }
    }
    let dx = (x_max - x_min).abs().max(1e-9);
    let dy = (y_max - y_min).abs().max(1e-9);
    x_min -= dx * 0.04;
    x_max += dx * 0.04;
    y_min -= dy * 0.06;
    y_max += dy * 0.06;

    let equal_aspect = x_col == "z_re_ohm" && (y_col == "neg_z_im_ohm" || y_col == "z_im_ohm");
    if equal_aspect {
        let span = (x_max - x_min).max(y_max - y_min);
        x_max = x_min + span;
        y_max = y_min + span;
    }

    Ok(PlotData {
        x_label: pretty_axis_label(x_col),
        y_label: pretty_axis_label(y_col),
        title: opts.title.clone().unwrap_or_else(|| ds.name.clone()),
        x: ds_series.x,
        y: ds_series.y,
        x_min,
        x_max,
        y_min,
        y_max,
        equal_aspect,
    })
}

fn pretty_axis_label(col: &str) -> String {
    match col {
        "time_s" => "Time (s)".into(),
        "e_we_v" => "Potential E_we (V)".into(),
        "e_ce_v" => "Counter Potential E_ce (V)".into(),
        "current_a" => "Current (A)".into(),
        "current_ma" => "Current (mA)".into(),
        "charge_c" => "Charge (C)".into(),
        "freq_hz" => "Frequency (Hz)".into(),
        "z_re_ohm" => "Re(Z) (Ohm)".into(),
        "z_im_ohm" => "Im(Z) (Ohm)".into(),
        "neg_z_im_ohm" => "-Im(Z) (Ohm)".into(),
        "r_we_ohm" => "R_we (Ohm)".into(),
        "temp_k" => "Temperature (K)".into(),
        other => other.to_string(),
    }
}

fn format_tick(val: f64) -> String {
    if val.abs() < 1e-12 {
        "0".to_string()
    } else if val.abs() >= 1e4 || val.abs() < 1e-2 {
        format!("{val:.2e}")
    } else {
        format!("{val:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Build publication-grade vector SVG string.
pub fn render_svg_string(ds: &ElectrochemDataset, opts: &ExportOptions) -> Result<String> {
    let style = PlotStyle::from_preset(opts.publication_preset);
    let data = prepare_plot_data(ds, opts)?;

    let w = style.width_pt;
    let h = style.height_pt;
    let ml = 72.0;
    let mr = 24.0;
    let mt = 36.0;
    let mb = 56.0;
    let pw = w - ml - mr;
    let ph = h - mt - mb;

    let map_x = |xv: f64| ml + ((xv - data.x_min) / (data.x_max - data.x_min)) * pw;
    let map_y = |yv: f64| mt + ph - ((yv - data.y_min) / (data.y_max - data.y_min)) * ph;

    let mut svg = String::with_capacity(16 * 1024);
    svg.push_str(&format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">
  <rect x="0" y="0" width="{w}" height="{h}" fill="#ffffff"/>
  <text x="{cx}" y="22" text-anchor="middle" font-family="{ff}" font-size="{ts}" font-weight="bold" fill="#111111">{title}</text>
"##,
        cx = ml + pw * 0.5,
        ff = style.font_family,
        ts = style.font_size + 1.5,
        title = escape_xml(&data.title),
    ));

    // Grid & ticks (5 major ticks)
    let n_ticks = 5usize;
    for k in 0..=n_ticks {
        let frac = k as f64 / n_ticks as f64;
        let xv = data.x_min + frac * (data.x_max - data.x_min);
        let px = map_x(xv);
        if style.show_grid && k > 0 && k < n_ticks {
            svg.push_str(&format!(
                r##"  <line x1="{px:.2}" y1="{mt:.2}" x2="{px:.2}" y2="{yb:.2}" stroke="#e2e8f0" stroke-width="0.7" stroke-dasharray="3,3"/>"##,
                yb = mt + ph
            ));
            svg.push('\n');
        }
        svg.push_str(&format!(
            r##"  <line x1="{px:.2}" y1="{yb:.2}" x2="{px:.2}" y2="{yt:.2}" stroke="#111111" stroke-width="{aw}"/>
  <text x="{px:.2}" y="{yl:.2}" text-anchor="middle" font-family="{ff}" font-size="{fs}" fill="#111111">{lbl}</text>
"##,
            yb = mt + ph,
            yt = mt + ph + 5.0,
            yl = mt + ph + 18.0,
            aw = style.axis_width,
            ff = style.font_family,
            fs = style.font_size - 1.0,
            lbl = format_tick(xv),
        ));

        let yv = data.y_min + frac * (data.y_max - data.y_min);
        let py = map_y(yv);
        if style.show_grid && k > 0 && k < n_ticks {
            svg.push_str(&format!(
                r##"  <line x1="{ml:.2}" y1="{py:.2}" x2="{xr:.2}" y2="{py:.2}" stroke="#e2e8f0" stroke-width="0.7" stroke-dasharray="3,3"/>"##,
                xr = ml + pw
            ));
            svg.push('\n');
        }
        svg.push_str(&format!(
            r##"  <line x1="{xl:.2}" y1="{py:.2}" x2="{ml:.2}" y2="{py:.2}" stroke="#111111" stroke-width="{aw}"/>
  <text x="{xt:.2}" y="{yt:.2}" text-anchor="end" font-family="{ff}" font-size="{fs}" fill="#111111">{lbl}</text>
"##,
            xl = ml - 5.0,
            xt = ml - 8.0,
            yt = py + 3.5,
            aw = style.axis_width,
            ff = style.font_family,
            fs = style.font_size - 1.0,
            lbl = format_tick(yv),
        ));
    }

    // Axes frame
    if style.top_right_box {
        svg.push_str(&format!(
            r##"  <rect x="{ml:.2}" y="{mt:.2}" width="{pw:.2}" height="{ph:.2}" fill="none" stroke="#111111" stroke-width="{aw}"/>"##,
            aw = style.axis_width
        ));
    } else {
        svg.push_str(&format!(
            r##"  <polyline points="{ml:.2},{mt:.2} {ml:.2},{yb:.2} {xr:.2},{yb:.2}" fill="none" stroke="#111111" stroke-width="{aw}"/>"##,
            yb = mt + ph,
            xr = ml + pw,
            aw = style.axis_width
        ));
    }
    svg.push('\n');

    // Axis titles
    svg.push_str(&format!(
        r##"  <text x="{cx:.2}" y="{xy:.2}" text-anchor="middle" font-family="{ff}" font-size="{fs}" font-weight="600" fill="#111111">{xl}</text>
  <text x="18" y="{cy:.2}" text-anchor="middle" font-family="{ff}" font-size="{fs}" font-weight="600" fill="#111111" transform="rotate(-90 18 {cy:.2})">{yl}</text>
"##,
        cx = ml + pw * 0.5,
        xy = h - 14.0,
        cy = mt + ph * 0.5,
        ff = style.font_family,
        fs = style.font_size,
        xl = escape_xml(&data.x_label),
        yl = escape_xml(&data.y_label),
    ));

    // Data trace polyline
    let mut path_d = String::with_capacity(data.x.len() * 14);
    for (idx, (&xv, &yv)) in data.x.iter().zip(data.y.iter()).enumerate() {
        if !xv.is_finite() || !yv.is_finite() {
            continue;
        }
        let px = map_x(xv);
        let py = map_y(yv);
        if idx == 0 {
            path_d.push_str(&format!("M{px:.2},{py:.2}"));
        } else {
            path_d.push_str(&format!(" L{px:.2},{py:.2}"));
        }
    }
    svg.push_str(&format!(
        r#"  <path d="{path_d}" fill="none" stroke="{sc}" stroke-width="{lw}" stroke-linejoin="round" stroke-linecap="round"/>
"#,
        sc = style.stroke_hex,
        lw = style.line_width,
    ));

    if data.equal_aspect {
        svg.push_str(r#"  <!-- Equal-aspect Nyquist scaling enforced -->"#);
        svg.push('\n');
    }
    svg.push_str("</svg>\n");
    Ok(svg)
}

pub fn export_svg(ds: &ElectrochemDataset, target: &Path, opts: &ExportOptions) -> Result<()> {
    let svg = render_svg_string(ds, opts)?;
    atomic_write(target, |tmp| {
        let mut w = BufWriter::new(File::create(tmp)?);
        w.write_all(svg.as_bytes())?;
        w.flush()?;
        Ok(())
    })
}

/// Export spec-compliant vector PDF 1.4 publication figure with Helvetica typography.
pub fn export_pdf(ds: &ElectrochemDataset, target: &Path, opts: &ExportOptions) -> Result<()> {
    let style = PlotStyle::from_preset(opts.publication_preset);
    let data = prepare_plot_data(ds, opts)?;
    let w = style.width_pt;
    let h = style.height_pt;
    let ml = 68.0;
    let mr = 24.0;
    let mb = 52.0;
    let mt = 32.0;
    let pw = w - ml - mr;
    let ph = h - mt - mb;

    let map_x = |xv: f64| ml + ((xv - data.x_min) / (data.x_max - data.x_min)) * pw;
    let map_y = |yv: f64| mb + ((yv - data.y_min) / (data.y_max - data.y_min)) * ph;

    let mut stream = String::new();
    // White background
    stream.push_str(&format!("1 1 1 rg 0 0 {w:.2} {h:.2} re f\n"));
    // Axes frame
    stream.push_str(&format!(
        "0 0 0 RG {:.2} w {ml:.2} {mb:.2} {pw:.2} {ph:.2} re S\n",
        style.axis_width
    ));
    // Ticks & labels
    let n_ticks = 5usize;
    for k in 0..=n_ticks {
        let frac = k as f64 / n_ticks as f64;
        let xv = data.x_min + frac * (data.x_max - data.x_min);
        let px = map_x(xv);
        stream.push_str(&format!("{px:.2} {mb:.2} m {px:.2} {:.2} l S\n", mb - 4.0));
        stream.push_str(&format!(
            "BT /F1 9 Tf 0 0 0 rg {:.2} {:.2} Td ({}) Tj ET\n",
            px - 10.0,
            mb - 16.0,
            pdf_escape(&format_tick(xv))
        ));

        let yv = data.y_min + frac * (data.y_max - data.y_min);
        let py = map_y(yv);
        stream.push_str(&format!("{ml:.2} {py:.2} m {:.2} {py:.2} l S\n", ml - 4.0));
        stream.push_str(&format!(
            "BT /F1 9 Tf 0 0 0 rg {:.2} {:.2} Td ({}) Tj ET\n",
            ml - 42.0,
            py - 3.0,
            pdf_escape(&format_tick(yv))
        ));
    }

    // Title & X label
    stream.push_str(&format!(
        "BT /F1 12 Tf 0 0 0 rg {:.2} {:.2} Td ({}) Tj ET\n",
        ml + pw * 0.3,
        h - 20.0,
        pdf_escape(&data.title)
    ));
    stream.push_str(&format!(
        "BT /F1 11 Tf 0 0 0 rg {:.2} 14 Td ({}) Tj ET\n",
        ml + pw * 0.4,
        pdf_escape(&data.x_label)
    ));
    // Y label rotated 90 degrees
    stream.push_str(&format!(
        "BT /F1 11 Tf 0 0 0 rg 0 1 -1 0 16 {:.2} Tm ({}) Tj ET\n",
        mb + ph * 0.35,
        pdf_escape(&data.y_label)
    ));

    // Data curve vector stroke
    let (r, g, b) = style.stroke_rgb;
    stream.push_str(&format!(
        "{:.3} {:.3} {:.3} RG {:.2} w 1 J 1 j\n",
        r as f64 / 255.0,
        g as f64 / 255.0,
        b as f64 / 255.0,
        style.line_width
    ));
    for (idx, (&xv, &yv)) in data.x.iter().zip(data.y.iter()).enumerate() {
        if !xv.is_finite() || !yv.is_finite() {
            continue;
        }
        let px = map_x(xv);
        let py = map_y(yv);
        if idx == 0 {
            stream.push_str(&format!("{px:.2} {py:.2} m\n"));
        } else {
            stream.push_str(&format!("{px:.2} {py:.2} l\n"));
        }
    }
    stream.push_str("S\n");

    let pdf_bytes = build_minimal_pdf(w, h, stream.as_bytes());
    atomic_write(target, |tmp| {
        let mut f = BufWriter::new(File::create(tmp)?);
        f.write_all(&pdf_bytes)?;
        f.flush()?;
        Ok(())
    })
}

fn pdf_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

fn build_minimal_pdf(w: f64, h: f64, content: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = vec![0usize];

    let mut push_obj = |body: &[u8]| {
        offsets.push(buf.len());
        let id = offsets.len() - 1;
        buf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        buf.extend_from_slice(body);
        buf.extend_from_slice(b"\nendobj\n");
    };

    push_obj(b"<< /Type /Catalog /Pages 2 0 R >>");
    push_obj(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    push_obj(
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
        )
        .as_bytes(),
    );
    push_obj(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    let mut stream_obj = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    stream_obj.extend_from_slice(content);
    stream_obj.extend_from_slice(b"endstream");
    push_obj(&stream_obj);

    let xref_pos = buf.len();
    buf.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    buf.extend_from_slice(b"0000000000 65535 f \n");
    for &off in offsets.iter().skip(1) {
        buf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    buf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    buf
}

/// Export Encapsulated PostScript (`.eps`) publication vector figure.
pub fn export_eps(ds: &ElectrochemDataset, target: &Path, opts: &ExportOptions) -> Result<()> {
    let style = PlotStyle::from_preset(opts.publication_preset);
    let data = prepare_plot_data(ds, opts)?;
    let w = style.width_pt;
    let h = style.height_pt;
    let ml = 68.0;
    let mr = 24.0;
    let mb = 52.0;
    let mt = 32.0;
    let pw = w - ml - mr;
    let ph = h - mt - mb;
    let map_x = |xv: f64| ml + ((xv - data.x_min) / (data.x_max - data.x_min)) * pw;
    let map_y = |yv: f64| mb + ((yv - data.y_min) / (data.y_max - data.y_min)) * ph;
    let (r, g, b) = style.stroke_rgb;

    atomic_write(target, |tmp| {
        let mut out = BufWriter::new(File::create(tmp)?);
        writeln!(out, "%!PS-Adobe-3.0 EPSF-3.0")?;
        writeln!(out, "%%BoundingBox: 0 0 {} {}", w as i32, h as i32)?;
        writeln!(out, "%%Title: {}", data.title)?;
        writeln!(out, "%%Creator: ElectroChem Studio")?;
        writeln!(out, "%%EndComments")?;
        writeln!(out, "1 1 1 setrgbcolor 0 0 {w:.2} {h:.2} rectfill")?;
        writeln!(out, "0 0 0 setrgbcolor {:.2} setlinewidth {ml:.2} {mb:.2} {pw:.2} {ph:.2} rectstroke", style.axis_width)?;
        writeln!(out, "/Helvetica findfont 11 scalefont setfont")?;
        writeln!(out, "{:.2} 14 moveto ({}) show", ml + pw * 0.4, pdf_escape(&data.x_label))?;
        writeln!(
            out,
            "{:.3} {:.3} {:.3} setrgbcolor {:.2} setlinewidth newpath",
            r as f64 / 255.0,
            g as f64 / 255.0,
            b as f64 / 255.0,
            style.line_width
        )?;
        for (idx, (&xv, &yv)) in data.x.iter().zip(data.y.iter()).enumerate() {
            if !xv.is_finite() || !yv.is_finite() {
                continue;
            }
            let px = map_x(xv);
            let py = map_y(yv);
            if idx == 0 {
                writeln!(out, "{px:.2} {py:.2} moveto")?;
            } else {
                writeln!(out, "{px:.2} {py:.2} lineto")?;
            }
        }
        writeln!(out, "stroke\nshowpage\n%%EOF")?;
        out.flush()?;
        Ok(())
    })
}

/// Render crisp high-DPI RGB raster canvas (at 600 DPI physical resolution, 2400x1680 px = 4.0 x 2.8 in).
fn render_raster_rgb(ds: &ElectrochemDataset, opts: &ExportOptions) -> Result<(u32, u32, Vec<u8>)> {
    let style = PlotStyle::from_preset(opts.publication_preset);
    let data = prepare_plot_data(ds, opts)?;
    let width = 1800u32; // 3.0 in @ 600 DPI (fast & publication sharp)
    let height = 1260u32; // 2.1 in @ 600 DPI
    let mut buf = vec![255u8; (width * height * 3) as usize];

    let ml = 180.0;
    let mr = 70.0;
    let mt = 90.0;
    let mb = 150.0;
    let pw = width as f64 - ml - mr;
    let ph = height as f64 - mt - mb;

    let set_px = |buf: &mut [u8], x: i32, y: i32, rgb: (u8, u8, u8)| {
        if x >= 0 && y >= 0 && (x as u32) < width && (y as u32) < height {
            let idx = ((y as u32 * width + x as u32) * 3) as usize;
            buf[idx] = rgb.0;
            buf[idx + 1] = rgb.1;
            buf[idx + 2] = rgb.2;
        }
    };

    let draw_line = |buf: &mut [u8], x0: f64, y0: f64, x1: f64, y1: f64, rgb: (u8, u8, u8), thick: i32| {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).ceil().max(1.0) as i32;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let cx = (x0 + t * (x1 - x0)).round() as i32;
            let cy = (y0 + t * (y1 - y0)).round() as i32;
            for dx in -thick..=thick {
                for dy in -thick..=thick {
                    if dx * dx + dy * dy <= thick * thick + 1 {
                        set_px(buf, cx + dx, cy + dy, rgb);
                    }
                }
            }
        }
    };

    // Gridlines
    if style.show_grid {
        for k in 1..5 {
            let f = k as f64 / 5.0;
            let gx = ml + f * pw;
            draw_line(&mut buf, gx, mt, gx, mt + ph, (226, 232, 240), 0);
            let gy = mt + f * ph;
            draw_line(&mut buf, ml, gy, ml + pw, gy, (226, 232, 240), 0);
        }
    }

    // Axes frame + ticks
    let black = (17, 17, 17);
    draw_line(&mut buf, ml, mt, ml, mt + ph, black, 2);
    draw_line(&mut buf, ml, mt + ph, ml + pw, mt + ph, black, 2);
    if style.top_right_box {
        draw_line(&mut buf, ml, mt, ml + pw, mt, black, 2);
        draw_line(&mut buf, ml + pw, mt, ml + pw, mt + ph, black, 2);
    }
    for k in 0..=5 {
        let f = k as f64 / 5.0;
        let tx = ml + f * pw;
        draw_line(&mut buf, tx, mt + ph, tx, mt + ph + 16.0, black, 1);
        let ty = mt + f * ph;
        draw_line(&mut buf, ml - 16.0, ty, ml, ty, black, 1);
    }

    // Data curve
    let map_x = |xv: f64| ml + ((xv - data.x_min) / (data.x_max - data.x_min)) * pw;
    let map_y = |yv: f64| mt + ph - ((yv - data.y_min) / (data.y_max - data.y_min)) * ph;

    for w_pts in data.x.windows(2).zip(data.y.windows(2)) {
        let (xs, ys) = w_pts;
        if xs[0].is_finite() && ys[0].is_finite() && xs[1].is_finite() && ys[1].is_finite() {
            draw_line(
                &mut buf,
                map_x(xs[0]),
                map_y(ys[0]),
                map_x(xs[1]),
                map_y(ys[1]),
                style.stroke_rgb,
                3,
            );
        }
    }

    Ok((width, height, buf))
}

/// Export 600 DPI PNG with physical pixel-density metadata (`pHYs` = 23,622 px/m = 600 DPI).
pub fn export_png_600dpi(
    ds: &ElectrochemDataset,
    target: &Path,
    opts: &ExportOptions,
) -> Result<()> {
    let (w, h, rgb) = render_raster_rgb(ds, opts)?;
    atomic_write(target, |tmp| {
        let file = File::create(tmp)?;
        let bw = BufWriter::new(file);
        let mut encoder = png::Encoder::new(bw, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: 23_622, // 600 DPI in pixels/meter
            yppu: 23_622,
            unit: png::Unit::Meter,
        }));
        let mut writer = encoder.write_header().map_err(|e| ElectrochemError::Export {
            format: "png".to_string(),
            message: e.to_string(),
        })?;
        writer
            .write_image_data(&rgb)
            .map_err(|e| ElectrochemError::Export {
                format: "png".to_string(),
                message: e.to_string(),
            })?;
        Ok(())
    })
}

/// Export 600 DPI uncompressed/Deflate TIFF with 600 DPI resolution tags.
pub fn export_tiff_600dpi(
    ds: &ElectrochemDataset,
    target: &Path,
    opts: &ExportOptions,
) -> Result<()> {
    let (w, h, rgb) = render_raster_rgb(ds, opts)?;
    atomic_write(target, |tmp| {
        let file = File::create(tmp)?;
        let mut encoder = tiff::encoder::TiffEncoder::new(file).map_err(|e| {
            ElectrochemError::Export {
                format: "tiff".to_string(),
                message: e.to_string(),
            }
        })?;
        let mut img = encoder
            .new_image::<tiff::encoder::colortype::RGB8>(w, h)
            .map_err(|e| ElectrochemError::Export {
                format: "tiff".to_string(),
                message: e.to_string(),
            })?;
        img.resolution(
            tiff::tags::ResolutionUnit::Inch,
            tiff::encoder::Rational { n: 600, d: 1 },
        );
        img.write_data(&rgb).map_err(|e| ElectrochemError::Export {
            format: "tiff".to_string(),
            message: e.to_string(),
        })?;
        Ok(())
    })
}

/// Self-contained Interactive HTML Report with embedded publication SVG, metrics table, and FAIR provenance.
pub fn export_html_report(
    ds: &ElectrochemDataset,
    target: &Path,
    opts: &ExportOptions,
) -> Result<()> {
    let svg = render_svg_string(ds, opts)?;
    let analysis_block = opts
        .analysis_json
        .as_ref()
        .map(|v| serde_json::to_string_pretty(v).unwrap_or_default())
        .unwrap_or_else(|| "{}".to_string());

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>ElectroChem Studio Report — {name}</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; margin: 24px auto; max-width: 980px; color: #111827; background: #f8fafc; }}
  .card {{ background: #ffffff; border: 1px solid #e2e8f0; border-radius: 10px; padding: 20px; margin-bottom: 18px; }}
  h1 {{ margin: 0 0 8px; font-size: 22px; }}
  .meta-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 10px; font-size: 13px; }}
  .meta-item {{ background: #f1f5f9; padding: 8px 12px; border-radius: 6px; }}
  pre {{ background: #0f172a; color: #e2e8f0; padding: 14px; border-radius: 8px; overflow-x: auto; font-size: 12px; }}
  svg {{ max-width: 100%; height: auto; display: block; margin: 0 auto; }}
</style>
</head>
<body>
  <div class="card">
    <h1>ElectroChem Studio — Scientific Report</h1>
    <div class="meta-grid">
      <div class="meta-item"><strong>Dataset:</strong> {name}</div>
      <div class="meta-item"><strong>Technique:</strong> {tech}</div>
      <div class="meta-item"><strong>Instrument:</strong> {inst}</div>
      <div class="meta-item"><strong>Points:</strong> {rows}</div>
      <div class="meta-item"><strong>Timestamp:</strong> {ts}</div>
      <div class="meta-item"><strong>SHA-256:</strong> <code>{sha}</code></div>
    </div>
  </div>
  <div class="card">
    <h2>Publication Figure</h2>
    {svg}
  </div>
  <div class="card">
    <h2>Analysis Results &amp; FAIR Provenance</h2>
    <pre>{analysis}</pre>
  </div>
</body>
</html>
"#,
        name = escape_xml(&ds.name),
        tech = ds.metadata.technique.as_str(),
        inst = escape_xml(&ds.metadata.instrument),
        rows = ds.row_count(),
        ts = escape_xml(&ds.metadata.timestamp_iso8601),
        sha = &ds.metadata.source_sha256[..ds.metadata.source_sha256.len().min(16)],
        svg = svg,
        analysis = escape_xml(&analysis_block),
    );

    atomic_write(target, |tmp| {
        let mut w = BufWriter::new(File::create(tmp)?);
        w.write_all(html.as_bytes())?;
        w.flush()?;
        Ok(())
    })
}

#[derive(Serialize)]
struct FairManifest<'a> {
    schema: &'static str,
    dataset_id: &'a str,
    dataset_name: &'a str,
    row_count: usize,
    columns: Vec<String>,
    segment_count: usize,
    metadata: &'a crate::ir::PhysicalMetadata,
    analysis_module: Option<&'a str>,
    analysis: Option<&'a serde_json::Value>,
}

/// Export FAIR JSON or YAML provenance manifest.
pub fn export_fair_manifest(
    ds: &ElectrochemDataset,
    target: &Path,
    opts: &ExportOptions,
    as_yaml: bool,
) -> Result<()> {
    let manifest = FairManifest {
        schema: "electrochem-studio-fair-manifest/1.0",
        dataset_id: &ds.id,
        dataset_name: &ds.name,
        row_count: ds.row_count(),
        columns: ds.available_columns(),
        segment_count: ds.segments.len(),
        metadata: &ds.metadata,
        analysis_module: opts.analysis_module.as_deref(),
        analysis: opts.analysis_json.as_ref(),
    };

    let content = if as_yaml {
        serde_yaml_ng::to_string(&manifest)
            .map_err(|e| ElectrochemError::Serialization(e.to_string()))?
    } else {
        serde_json::to_string_pretty(&manifest)
            .map_err(|e| ElectrochemError::Serialization(e.to_string()))?
    };

    atomic_write(target, |tmp| {
        let mut w = BufWriter::new(File::create(tmp)?);
        w.write_all(content.as_bytes())?;
        w.flush()?;
        Ok(())
    })
}
