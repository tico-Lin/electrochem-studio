use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;

use crate::error::{ElectrochemError, Result};
use crate::export::atomic_write;

/// Supported WYSIWYG active-view figure export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WysiwygFormat {
    Svg,
    Png600,
    Pdf,
}

/// Save a WYSIWYG active analysis view captured directly from the rendered chart deck
/// into `.svg`, 600 DPI `.png` (with `pHYs` 23622 px/m metadata), or a self-contained `.pdf`.
pub fn save_wysiwyg_export(
    target_path: &Path,
    format: WysiwygFormat,
    svg_markup: Option<&str>,
    png_base64: Option<&str>,
    title: Option<&str>,
) -> Result<String> {
    match format {
        WysiwygFormat::Svg => {
            let svg = svg_markup
                .map(str::trim)
                .filter(|s| !s.is_empty() && (s.starts_with("<svg") || s.starts_with("<?xml")))
                .ok_or_else(|| {
                    ElectrochemError::InvalidParameter(
                        "WYSIWYG SVG export requires valid SVG markup".to_string(),
                    )
                })?;
            atomic_write(target_path, |tmp| {
                fs::write(tmp, svg.as_bytes())?;
                Ok(())
            })?;
        }
        WysiwygFormat::Png600 => {
            let raw_png = decode_png_base64(png_base64)?;
            let png_with_dpi = inject_png_600dpi_phys(&raw_png);
            atomic_write(target_path, |tmp| {
                fs::write(tmp, &png_with_dpi)?;
                Ok(())
            })?;
        }
        WysiwygFormat::Pdf => {
            let raw_png = decode_png_base64(png_base64)?;
            let pdf_bytes = build_pdf_from_png(&raw_png, title.unwrap_or("ElectroChem Studio"))?;
            atomic_write(target_path, |tmp| {
                fs::write(tmp, &pdf_bytes)?;
                Ok(())
            })?;
        }
    }
    Ok(target_path.to_string_lossy().to_string())
}

fn decode_png_base64(input: Option<&str>) -> Result<Vec<u8>> {
    let raw_str = input
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ElectrochemError::InvalidParameter(
                "WYSIWYG raster/PDF export requires a base64 PNG payload".to_string(),
            )
        })?;
    let b64 = match raw_str.split_once("base64,") {
        Some((_, rest)) => rest,
        None => raw_str,
    };
    let bytes = decode_base64_rfc4648(b64)?;
    if bytes.len() < 8 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(ElectrochemError::InvalidParameter(
            "Decoded payload is not a valid PNG image".to_string(),
        ));
    }
    Ok(bytes)
}

/// Pure-Rust RFC 4648 standard base64 decoder (zero external crate dependency).
fn decode_base64_rfc4648(s: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity((s.len() / 4) * 3);
    let mut buf = [0u8; 4];
    let mut count = 0usize;
    let mut pad = 0usize;

    for b in s.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                0
            }
            _ => {
                return Err(ElectrochemError::InvalidParameter(
                    "Invalid base64 character in WYSIWYG payload".to_string(),
                ));
            }
        };
        buf[count] = val;
        count += 1;
        if count == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            if pad < 2 {
                out.push((buf[1] << 4) | (buf[2] >> 2));
            }
            if pad == 0 {
                out.push((buf[2] << 6) | buf[3]);
            }
            count = 0;
            pad = 0;
        }
    }
    Ok(out)
}

/// Inject a `pHYs` chunk declaring 600 DPI (23,622 pixels per meter) immediately after `IHDR`
/// if the PNG does not already contain a `pHYs` chunk.
fn inject_png_600dpi_phys(png_bytes: &[u8]) -> Vec<u8> {
    if png_bytes.len() < 33 || png_bytes.windows(4).any(|w| w == b"pHYs") {
        return png_bytes.to_vec();
    }
    // PNG signature (8 bytes) + IHDR chunk (4 len + 4 type + 13 data + 4 crc = 25 bytes) = 33 bytes
    let insert_pos = 33usize;
    let ppm: u32 = 23_622; // 600 DPI / 0.0254 m/in
    let mut chunk_body = Vec::with_capacity(13);
    chunk_body.extend_from_slice(b"pHYs");
    chunk_body.extend_from_slice(&ppm.to_be_bytes());
    chunk_body.extend_from_slice(&ppm.to_be_bytes());
    chunk_body.push(1u8); // unit = meter
    let crc = crc32_ieee(&chunk_body);

    let mut out = Vec::with_capacity(png_bytes.len() + 21);
    out.extend_from_slice(&png_bytes[..insert_pos]);
    out.extend_from_slice(&9u32.to_be_bytes());
    out.extend_from_slice(&chunk_body);
    out.extend_from_slice(&crc.to_be_bytes());
    out.extend_from_slice(&png_bytes[insert_pos..]);
    out
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Decode a PNG payload into flat 24-bit RGB (alpha-composited over pure white) and wrap it
/// inside a valid, self-contained PDF 1.4 single-page publication document.
fn build_pdf_from_png(png_bytes: &[u8], title: &str) -> Result<Vec<u8>> {
    let decoder = png::Decoder::new(Cursor::new(png_bytes));
    let mut reader = decoder.read_info().map_err(|e| ElectrochemError::Export {
        format: "pdf".to_string(),
        message: format!("PNG decode error for PDF export: {e}"),
    })?;
    let mut img_buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut img_buf)
        .map_err(|e| ElectrochemError::Export {
            format: "pdf".to_string(),
            message: format!("PNG frame decode error: {e}"),
        })?;
    let bytes = &img_buf[..info.buffer_size()];
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return Err(ElectrochemError::Export {
            format: "pdf".to_string(),
            message: "Empty image dimensions".to_string(),
        });
    }

    let mut rgb = Vec::with_capacity(width * height * 3);
    match info.color_type {
        png::ColorType::Rgb => rgb.extend_from_slice(bytes),
        png::ColorType::Rgba => {
            for px in bytes.chunks_exact(4) {
                let a = u16::from(px[3]);
                let inv = 255 - a;
                rgb.push(((u16::from(px[0]) * a + 255 * inv) / 255) as u8);
                rgb.push(((u16::from(px[1]) * a + 255 * inv) / 255) as u8);
                rgb.push(((u16::from(px[2]) * a + 255 * inv) / 255) as u8);
            }
        }
        png::ColorType::Grayscale => {
            for &g in bytes {
                rgb.extend_from_slice(&[g, g, g]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in bytes.chunks_exact(2) {
                let a = u16::from(px[1]);
                let inv = 255 - a;
                let v = ((u16::from(px[0]) * a + 255 * inv) / 255) as u8;
                rgb.extend_from_slice(&[v, v, v]);
            }
        }
        png::ColorType::Indexed => {
            return Err(ElectrochemError::Export {
                format: "pdf".to_string(),
                message: "Indexed PNG not supported for PDF WYSIWYG export".to_string(),
            });
        }
    }

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&rgb)?;
    let compressed_rgb = encoder.finish()?;

    // Page size in PDF points (1 inch = 72 pt); fit image cleanly inside 10 x 6.5 in publication canvas
    let aspect = width as f64 / height as f64;
    let page_w_pt = 720.0f64;
    let page_h_pt = (page_w_pt / aspect).clamp(240.0, 960.0);
    let safe_title: String = title
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .map(|c| if c == '(' || c == ')' || c == '\\' { ' ' } else { c })
        .take(120)
        .collect();

    let content_stream = format!(
        "q\n{page_w_pt:.2} 0 0 {page_h_pt:.2} 0 0 cm\n/Im0 Do\nQ\n"
    );

    let mut pdf = Vec::with_capacity(compressed_rgb.len() + 2048);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = Vec::with_capacity(6);

    // Obj 1: Catalog
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // Obj 2: Pages
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");

    // Obj 3: Page
    offsets.push(pdf.len());
    let obj3 = format!(
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w_pt:.2} {page_h_pt:.2}] \
         /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>\nendobj\n"
    );
    pdf.extend_from_slice(obj3.as_bytes());

    // Obj 4: Image XObject (FlateDecode RGB)
    offsets.push(pdf.len());
    let obj4_hdr = format!(
        "4 0 obj\n<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
         /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
        compressed_rgb.len()
    );
    pdf.extend_from_slice(obj4_hdr.as_bytes());
    pdf.extend_from_slice(&compressed_rgb);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");

    // Obj 5: Content stream
    offsets.push(pdf.len());
    let obj5 = format!(
        "5 0 obj\n<< /Length {} >>\nstream\n{content_stream}endstream\nendobj\n",
        content_stream.len()
    );
    pdf.extend_from_slice(obj5.as_bytes());

    // Obj 6: Info dictionary
    offsets.push(pdf.len());
    let obj6 = format!(
        "6 0 obj\n<< /Title ({safe_title}) /Creator (ElectroChem Studio) >>\nendobj\n"
    );
    pdf.extend_from_slice(obj6.as_bytes());

    let xref_pos = pdf.len();
    let xref_hdr = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    pdf.extend_from_slice(xref_hdr.as_bytes());
    for off in &offsets {
        let entry = format!("{off:010} 00000 n \n");
        pdf.extend_from_slice(entry.as_bytes());
    }
    let trailer = format!(
        "trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
        offsets.len() + 1
    );
    pdf.extend_from_slice(trailer.as_bytes());
    Ok(pdf)
}
