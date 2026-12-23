use calamine::{open_workbook, Data, Reader, Xlsx};
use regex::Regex;
use serde_json::Value;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use zip::ZipArchive;

use crate::error::{
    read_f32_le, read_f64_be, read_i32_le, read_i64_le, read_u32_le, ElectrochemError, Result,
};
use crate::ingest::generic_text::{decode_text_auto, map_columns_into_dataset};
use crate::ir::{sha256_file, ElectrochemDataset, SegmentIndex, SegmentPhase, Technique};

fn init_dataset(path: &Path, instrument: &str, format: &str) -> Result<ElectrochemDataset> {
    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset")
        .to_string();
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("dataset")
        .to_string();
    let mut ds = ElectrochemDataset::new(id, name);
    ds.source_path = Some(path.to_string_lossy().to_string());
    ds.metadata.instrument = instrument.to_string();
    ds.metadata.source_format = format.to_string();
    ds.metadata.source_sha256 = sha256_file(path)?;
    Ok(ds)
}

/// 1. Gamry `.dta` (EXPLAIN / CURVE / ZCURVE)
pub fn read_gamry_dta(path: &Path) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let (text, _) = decode_text_auto(&raw, None);
    let mut ds = init_dataset(path, "Gamry Instruments", "gamry_dta")?;

    let mut headers: Vec<String> = Vec::new();
    let mut cols: Vec<Vec<f64>> = Vec::new();
    let mut in_table = false;
    let mut expect_headers = false;
    let mut skip_units_row = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').map(str::trim).collect();
        if parts.len() >= 2 {
            match parts[0] {
                "TAG" => {
                    let tag = parts[1].to_uppercase();
                    ds.metadata.technique = match tag.as_str() {
                        "CV" => Technique::CV,
                        "LSV" | "TAFEL" | "POLARIZATION" => Technique::LSV,
                        "EISPOT" | "EISGALV" | "EISHYBRID" => Technique::PEIS,
                        "MOTT" => Technique::MottSchottky,
                        "CHRONOA" => Technique::CA,
                        "CHRONOP" | "PWRCHARGE" | "PWRDISCHARGE" => Technique::GCD,
                        "CORPOT" | "OCV" => Technique::OCV,
                        _ => Technique::detect_from_text(&tag),
                    };
                }
                "AREA" if parts.len() >= 3 => {
                    if let Ok(a) = parts[2].replace(',', ".").parse::<f64>() {
                        ds.metadata.electrode_area_cm2 = Some(a);
                    }
                }
                "SCANRATE" if parts.len() >= 3 => {
                    if let Ok(sr) = parts[2].replace(',', ".").parse::<f64>() {
                        // Gamry SCANRATE is mV/s
                        ds.metadata.scan_rate_v_s = Some(sr * 1e-3);
                    }
                }
                _ => {}
            }
        }

        if trimmed.starts_with("CURVE") || trimmed.starts_with("ZCURVE") || trimmed.starts_with("OCVCURVE") {
            expect_headers = true;
            in_table = false;
            continue;
        }

        if expect_headers {
            let hdr_toks: Vec<String> = trimmed
                .split('\t')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if hdr_toks.len() >= 2 {
                headers = hdr_toks;
                cols = vec![Vec::new(); headers.len()];
                expect_headers = false;
                skip_units_row = true;
            }
            continue;
        }

        if skip_units_row {
            // Second row under CURVE is units (`#`, `s`, `V`, `A`, `Hz`, `ohm`, ...)
            let unit_toks: Vec<&str> = trimmed
                .split('\t')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            for (h, u) in headers.iter_mut().zip(unit_toks.iter()) {
                if !u.is_empty() && *u != "#" && !h.contains('/') {
                    *h = format!("{h}/{u}");
                }
            }
            skip_units_row = false;
            in_table = true;
            continue;
        }

        if in_table {
            let vals: Vec<&str> = trimmed
                .split('\t')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if vals.len() < headers.len().min(2) {
                continue;
            }
            let parsed: Vec<Option<f64>> = (0..headers.len())
                .map(|i| vals.get(i).and_then(|s| s.replace(',', ".").parse::<f64>().ok()))
                .collect();
            if parsed.iter().filter(|x| x.is_some()).count() >= 2 {
                for (i, v) in parsed.into_iter().enumerate() {
                    cols[i].push(v.unwrap_or(f64::NAN));
                }
            }
        }
    }

    if headers.is_empty() || cols.first().is_none_or(Vec::is_empty) {
        return Err(ElectrochemError::Parse {
            format: "gamry_dta".to_string(),
            message: "No CURVE/ZCURVE table rows found in Gamry .dta file".to_string(),
        });
    }

    map_columns_into_dataset(&headers, cols, None, &mut ds);
    ds.ensure_segments();
    Ok(ds)
}

/// 2. CH Instruments (CHI) `.txt` and binary `.bin`
pub fn read_chi_file(path: &Path) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    if ext == "bin" && !raw.is_empty() && raw.iter().take(64).any(|&b| b == 0) {
        return read_chi_bin(path, &raw);
    }

    let (text, _) = decode_text_auto(&raw, None);
    let mut ds = init_dataset(path, "CH Instruments", "chi_txt")?;
    ds.metadata.technique = Technique::detect_from_text(&text[..text.len().min(1024)]);

    static RE_CHI_SR: OnceLock<Regex> = OnceLock::new();
    let re_sr = RE_CHI_SR.get_or_init(|| {
        Regex::new(r"(?i)Scan\s*Rate\s*\(V/s\)\s*=\s*([-+]?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?)")
            .expect("static regex: RE_CHI_SR")
    });
    if let Some(cap) = re_sr.captures(&text) {
        if let Ok(sr) = cap[1].parse::<f64>() {
            ds.metadata.scan_rate_v_s = Some(sr);
        }
    }

    let lines: Vec<&str> = text.lines().collect();
    let mut hdr_idx = None;
    for (idx, line) in lines.iter().enumerate() {
        let ll = line.to_lowercase();
        if (ll.contains("potential/v") && ll.contains("current/a"))
            || (ll.contains("freq/hz") && ll.contains("z'/ohm"))
            || (ll.contains("time/sec") && (ll.contains("current/a") || ll.contains("potential/v")))
        {
            hdr_idx = Some(idx);
            break;
        }
    }

    let Some(hidx) = hdr_idx else {
        return super::generic_text::read_delimited_text(path, None);
    };

    let sep = if lines[hidx].contains(',') { ',' } else { '\t' };
    let headers: Vec<String> = lines[hidx]
        .split(sep)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let mut cols = vec![Vec::new(); headers.len()];

    for line in lines.iter().skip(hidx + 1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let toks: Vec<&str> = trimmed.split(sep).map(str::trim).collect();
        if toks.len() < headers.len() {
            continue;
        }
        if toks.iter().take(2).all(|t| t.parse::<f64>().is_ok()) {
            for (i, t) in toks.iter().take(headers.len()).enumerate() {
                cols[i].push(t.parse::<f64>().unwrap_or(f64::NAN));
            }
        }
    }

    map_columns_into_dataset(&headers, cols, None, &mut ds);
    ds.ensure_segments();
    Ok(ds)
}

fn read_chi_bin(path: &Path, raw: &[u8]) -> Result<ElectrochemDataset> {
    let mut ds = init_dataset(path, "CH Instruments", "chi_bin")?;
    // CHI binary files have an ASCII header block followed by IEEE-754 f32 arrays (Potential, Current)
    // Scan for "Potential/V" or float data offset after the standard 4096-byte or 1024-byte header
    let hdr_end = raw.len().min(4096);
    let hdr_text = String::from_utf8_lossy(&raw[..hdr_end]);
    ds.metadata.technique = Technique::detect_from_text(&hdr_text);

    // Try standard CHI binary layout: header ends at first aligned f32 sequence after metadata
    let data_offset = if raw.len() > 4096 && raw[..4096].windows(4).any(|w| w == b"CHI ") {
        4096usize
    } else if raw.len() > 1024 {
        1024usize
    } else {
        64usize.min(raw.len())
    };

    let rem = &raw[data_offset..];
    let n_pairs = rem.len() / 8;
    if n_pairs == 0 {
        return Err(ElectrochemError::Parse {
            format: "chi_bin".to_string(),
            message: "No float data records found in CHI .bin file".to_string(),
        });
    }
    ds.e_we_v.reserve(n_pairs);
    ds.current_a.reserve(n_pairs);
    for i in 0..n_pairs {
        let Some(v32) = read_f32_le(rem, i * 8) else {
            break;
        };
        let Some(c32) = read_f32_le(rem, i * 8 + 4) else {
            break;
        };
        let v = v32 as f64;
        let curr = c32 as f64;
        if v.is_finite() && curr.is_finite() {
            ds.e_we_v.push(v);
            ds.current_a.push(curr);
        }
    }
    ds.ensure_segments();
    Ok(ds)
}

/// 3. Scribner ZView / ZPlot `.z` / `.z60`
pub fn read_zview_file(path: &Path) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let (text, _) = decode_text_auto(&raw, None);
    let mut ds = init_dataset(path, "Scribner ZView", "zview_z")?;
    ds.metadata.technique = Technique::PEIS;

    let mut freq = Vec::new();
    let mut time_s = Vec::new();
    let mut z_re = Vec::new();
    let mut z_im = Vec::new();
    let mut in_data = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.to_lowercase().starts_with("end comments") {
            in_data = true;
            continue;
        }
        let toks: Vec<&str> = trimmed
            .split(|c: char| c == ',' || c == '\t' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .collect();
        if !in_data {
            if toks.len() >= 6 && toks.iter().take(6).all(|t| t.parse::<f64>().is_ok()) {
                in_data = true;
            } else {
                continue;
            }
        }
        if toks.len() >= 6 {
            if let (Ok(f), Ok(t), Ok(zr), Ok(zi)) = (
                toks[0].parse::<f64>(),
                toks[3].parse::<f64>(),
                toks[4].parse::<f64>(),
                toks[5].parse::<f64>(),
            ) {
                freq.push(f);
                time_s.push(t);
                z_re.push(zr);
                z_im.push(zi);
            }
        }
    }

    if freq.is_empty() {
        return Err(ElectrochemError::Parse {
            format: "zview".to_string(),
            message: "No impedance rows found in ZView .z/.z60 file".to_string(),
        });
    }

    ds.time_s = time_s;
    ds.freq_hz = Some(freq);
    ds.z_re_ohm = Some(z_re);
    ds.z_im_ohm = Some(z_im);
    ds.ensure_segments();
    Ok(ds)
}

/// 4. PalmSens `.pssession` (JSON, UTF-16LE or UTF-8, optionally ZIP-wrapped)
pub fn read_palmsens_pssession(path: &Path) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let json_text = if raw.starts_with(b"PK\x03\x04") {
        let cursor = std::io::Cursor::new(&raw);
        let mut archive = ZipArchive::new(cursor).map_err(|e| ElectrochemError::Parse {
            format: "pssession".to_string(),
            message: e.to_string(),
        })?;
        let mut content = String::new();
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).map_err(|e| ElectrochemError::Parse {
                format: "pssession".to_string(),
                message: e.to_string(),
            })?;
            if f.name().ends_with(".json") || f.name().ends_with(".pssession") || i == 0 {
                let mut buf = Vec::new();
                f.read_to_end(&mut buf)?;
                content = decode_utf16_or_utf8(&buf);
                break;
            }
        }
        content
    } else {
        decode_utf16_or_utf8(&raw)
    };

    let clean = json_text.trim_start_matches('\u{feff}').trim_end_matches('\0');
    let root: Value = serde_json::from_str(clean).map_err(|e| ElectrochemError::Parse {
        format: "pssession".to_string(),
        message: format!("Invalid PalmSens JSON: {e}"),
    })?;

    let mut ds = init_dataset(path, "PalmSens", "palmsens_pssession")?;

    let meas = root
        .get("Measurements")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .unwrap_or(&root);

    if let Some(title) = meas.get("Title").and_then(|v| v.as_str()) {
        ds.metadata.technique = Technique::detect_from_text(title);
    }

    let values = meas
        .get("DataSet")
        .and_then(|d| d.get("Values"))
        .and_then(|v| v.as_array())
        .or_else(|| root.get("Values").and_then(|v| v.as_array()))
        .ok_or_else(|| ElectrochemError::Parse {
            format: "pssession".to_string(),
            message: "Missing DataSet.Values array in .pssession".to_string(),
        })?;

    let mut headers = Vec::new();
    let mut cols = Vec::new();
    for arr_obj in values {
        let desc = arr_obj
            .get("Description")
            .and_then(|v| v.as_str())
            .unwrap_or("col");
        let unit = arr_obj
            .get("Unit")
            .and_then(|u| u.get("Type").or(Some(u)))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let hdr = if unit.is_empty() {
            desc.to_string()
        } else {
            format!("{desc}/{unit}")
        };
        if let Some(dv) = arr_obj.get("DataValues").and_then(|v| v.as_array()) {
            let nums: Vec<f64> = dv
                .iter()
                .map(|x| {
                    x.get("V")
                        .and_then(Value::as_f64)
                        .or_else(|| x.as_f64())
                        .unwrap_or(f64::NAN)
                })
                .collect();
            headers.push(hdr);
            cols.push(nums);
        }
    }

    map_columns_into_dataset(&headers, cols, None, &mut ds);
    ds.ensure_segments();
    Ok(ds)
}

fn decode_utf16_or_utf8(raw: &[u8]) -> String {
    if raw.starts_with(&[0xFF, 0xFE]) || (raw.len() >= 4 && raw[1] == 0 && raw[3] == 0) {
        let slice = raw.strip_prefix(&[0xFF, 0xFE]).unwrap_or(raw);
        let u16s: Vec<u16> = slice
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        decode_text_auto(raw, Some("utf-8")).0
    }
}

/// 5. Autolab / Metrohm NOVA `.nox` (ZIP container with XML/CSV/TXT payloads or uncompressed XML)
pub fn read_autolab_nox(path: &Path) -> Result<ElectrochemDataset> {
    let file = File::open(path)?;
    let mut ds = init_dataset(path, "Metrohm Autolab (NOVA)", "autolab_nox")?;

    if let Ok(mut archive) = ZipArchive::new(file) {
        let mut headers = Vec::new();
        let mut cols: Vec<Vec<f64>> = Vec::new();
        let mut tech_hint = String::new();

        for i in 0..archive.len() {
            let Ok(mut entry) = archive.by_index(i) else {
                continue;
            };
            let ename = entry.name().to_lowercase();
            if ename.ends_with(".xml") || ename.ends_with(".nox") || ename.ends_with(".txt") || ename.ends_with(".csv") {
                let mut raw_buf = Vec::new();
                if entry.read_to_end(&mut raw_buf).is_ok() {
                    let (buf, _) = decode_text_auto(&raw_buf, None);
                    if tech_hint.is_empty() && buf.len() > 20 {
                        tech_hint = buf[..buf.len().min(2048)].to_string();
                    }
                    if let Some((h, c)) = parse_nox_xml_signals(&buf) {
                        headers.extend(h);
                        cols.extend(c);
                    } else if (ename.ends_with(".csv") || ename.ends_with(".txt")) && headers.is_empty() {
                        if let Some((h, c)) = parse_delimited_table_str(&buf) {
                            headers.extend(h);
                            cols.extend(c);
                        }
                    }
                }
            }
        }
        if !headers.is_empty() {
            if !tech_hint.is_empty() {
                let detected = Technique::detect_from_text(&tech_hint);
                if detected != Technique::Generic {
                    ds.metadata.technique = detected;
                }
            }
            map_columns_into_dataset(&headers, cols, None, &mut ds);
            finalize_metrohm_dataset(&mut ds);
            return Ok(ds);
        }
    }

    // Fallback: XML directly on disk (uncompressed .nox XML)
    let raw = fs::read(path)?;
    let (text, _) = decode_text_auto(&raw, None);
    let detected = Technique::detect_from_text(&text[..text.len().min(2048)]);
    if detected != Technique::Generic {
        ds.metadata.technique = detected;
    }
    if let Some((headers, cols)) = parse_nox_xml_signals(&text) {
        map_columns_into_dataset(&headers, cols, None, &mut ds);
        finalize_metrohm_dataset(&mut ds);
        return Ok(ds);
    }

    Err(ElectrochemError::Parse {
        format: "autolab_nox".to_string(),
        message: "Could not locate NOVA signal arrays inside .nox container".to_string(),
    })
}

fn finalize_metrohm_dataset(ds: &mut ElectrochemDataset) {
    if ds.z_re_ohm.is_some() && ds.z_im_ohm.is_some() {
        ds.metadata.technique = Technique::PEIS;
    } else if ds.metadata.technique == Technique::Generic {
        if ds.extra_columns.contains_key("cycle_number")
            || (ds.e_we_v.len() >= 20 && has_potential_reversal(&ds.e_we_v))
        {
            ds.metadata.technique = Technique::CV;
        } else if !ds.e_we_v.is_empty() && !ds.current_a.is_empty() {
            ds.metadata.technique = Technique::LSV;
        }
    }
    ds.ensure_segments();
    super::biologic::infer_missing_params_from_signals(ds);
}

fn has_potential_reversal(v: &[f64]) -> bool {
    if v.len() < 10 {
        return false;
    }
    let min_v = v.iter().copied().fold(f64::INFINITY, f64::min);
    let max_v = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = max_v - min_v;
    if span <= 1e-6 {
        return false;
    }
    let mut saw_up = false;
    let mut saw_down = false;
    let mut prev = v[0];
    for &x in v.iter().skip(1) {
        let d = x - prev;
        if d > span * 0.15 {
            saw_up = true;
            prev = x;
        } else if d < -span * 0.15 {
            saw_down = true;
            prev = x;
        }
    }
    saw_up && saw_down
}

fn parse_delimited_table_str(text: &str) -> Option<(Vec<String>, Vec<Vec<f64>>)> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    if lines.len() < 2 {
        return None;
    }
    let sep = if lines[0].contains(';') {
        ';'
    } else if lines[0].contains('\t') {
        '\t'
    } else {
        ','
    };
    let headers: Vec<String> = lines[0]
        .split(sep)
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if headers.len() < 2 {
        return None;
    }
    let mut cols = vec![Vec::new(); headers.len()];
    for line in lines.iter().skip(1) {
        let toks: Vec<&str> = line.split(sep).map(|s| s.trim().trim_matches('"')).collect();
        if toks.len() < headers.len().min(2) {
            continue;
        }
        let mut parsed = Vec::with_capacity(headers.len());
        let mut valid = 0usize;
        for c in 0..headers.len() {
            let v = toks
                .get(c)
                .and_then(|t| {
                    if sep != ',' {
                        t.replace(',', ".").parse::<f64>().ok()
                    } else {
                        t.parse::<f64>().ok()
                    }
                })
                .unwrap_or(f64::NAN);
            if v.is_finite() {
                valid += 1;
            }
            parsed.push(v);
        }
        if valid >= 2 {
            for (c, v) in parsed.into_iter().enumerate() {
                cols[c].push(v);
            }
        }
    }
    if cols.first().is_none_or(Vec::is_empty) {
        None
    } else {
        Some((headers, cols))
    }
}

fn parse_nox_xml_signals(xml: &str) -> Option<(Vec<String>, Vec<Vec<f64>>)> {
    use quick_xml::events::Event;
    use quick_xml::Reader;

    let mut reader = Reader::from_str(xml);
    let mut headers = Vec::new();
    let mut cols = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_unit: Option<String> = None;
    let mut in_values = false;
    let mut in_item_value = false;
    let mut current_vec: Vec<f64> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                if tag == "signal" || tag == "column" || tag == "dataarray" || tag == "plotdata" {
                    current_unit = None;
                    for attr in e.attributes().flatten() {
                        let k = String::from_utf8_lossy(attr.key.as_ref()).to_lowercase();
                        let v = String::from_utf8_lossy(&attr.value).to_string();
                        if k == "name" || k == "caption" || k == "id" || k == "displayname" {
                            current_name = Some(v);
                        } else if k == "unit" || k == "units" {
                            current_unit = Some(v);
                        }
                    }
                } else if tag == "values" || tag == "data" {
                    in_values = true;
                    current_vec.clear();
                } else if in_values && (tag == "value" || tag == "v" || tag == "double") {
                    in_item_value = true;
                }
            }
            Ok(Event::Text(e)) if in_values => {
                if let Ok(txt) = e.unescape() {
                    if in_item_value {
                        if let Ok(num) = txt.trim().replace(',', ".").parse::<f64>() {
                            current_vec.push(num);
                        }
                    } else {
                        let nums: Vec<f64> = txt
                            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                            .filter_map(|t| t.trim().parse::<f64>().ok())
                            .collect();
                        current_vec.extend(nums);
                    }
                }
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                if tag == "value" || tag == "v" || tag == "double" {
                    in_item_value = false;
                } else if tag == "values" || tag == "data" {
                    in_values = false;
                    if !current_vec.is_empty() {
                        let base_name = current_name
                            .take()
                            .unwrap_or_else(|| format!("signal_{}", headers.len()));
                        let full_name = match current_unit.take() {
                            Some(u) if !u.is_empty() && !base_name.contains(&u) => {
                                format!("{base_name} ({u})")
                            }
                            _ => base_name,
                        };
                        headers.push(full_name);
                        cols.push(std::mem::take(&mut current_vec));
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    if headers.is_empty() {
        None
    } else {
        Some((headers, cols))
    }
}

/// 6. Ivium `.idf`
pub fn read_ivium_idf(path: &Path) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let (text, _) = decode_text_auto(&raw, None);
    let mut ds = init_dataset(path, "Ivium Technologies", "ivium_idf")?;
    let lines: Vec<&str> = text.lines().collect();

    let mut i = 0;
    while i < lines.len() {
        let l = lines[i].trim();
        if l.eq_ignore_ascii_case("Scanrate") && i + 1 < lines.len() {
            if let Ok(v) = lines[i + 1].trim().parse::<f64>() {
                ds.metadata.scan_rate_v_s = Some(v * 1e-3);
            }
        } else if l.eq_ignore_ascii_case("primary_data") && i + 3 < lines.len() {
            let n_cols = lines[i + 1].trim().parse::<usize>().unwrap_or(3);
            let n_pts = lines[i + 2].trim().parse::<usize>().unwrap_or(0);
            let mut cols = vec![Vec::with_capacity(n_pts); n_cols];
            for row_line in lines.iter().skip(i + 3).take(n_pts) {
                let toks: Vec<f64> = row_line
                    .split_whitespace()
                    .filter_map(|t| t.parse::<f64>().ok())
                    .collect();
                if toks.len() >= n_cols {
                    for c in 0..n_cols {
                        cols[c].push(toks[c]);
                    }
                }
            }
            let is_eis = text.to_lowercase().contains("impedance")
                || text.to_lowercase().contains("eis");
            if is_eis && n_cols >= 3 {
                ds.metadata.technique = Technique::PEIS;
                ds.z_re_ohm = Some(cols[0].clone());
                ds.z_im_ohm = Some(cols[1].clone());
                ds.freq_hz = Some(cols[2].clone());
            } else if n_cols >= 3 {
                ds.time_s = cols[0].clone();
                ds.current_a = cols[1].clone();
                ds.e_we_v = cols[2].clone();
            } else if n_cols == 2 {
                ds.e_we_v = cols[0].clone();
                ds.current_a = cols[1].clone();
            }
            ds.ensure_segments();
            return Ok(ds);
        }
        i += 1;
    }

    Err(ElectrochemError::Parse {
        format: "ivium_idf".to_string(),
        message: "Missing primary_data block in Ivium .idf file".to_string(),
    })
}

/// 7. Zahner `.ism` (Thales impedance format — binary or ASCII export)
pub fn read_zahner_ism(path: &Path) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let mut ds = init_dataset(path, "Zahner-Elektrik", "zahner_ism")?;
    ds.metadata.technique = Technique::PEIS;

    // Check ASCII Zahner text format first
    if let Ok(text) = std::str::from_utf8(&raw) {
        if text.contains("Freq") || text.contains("Ohm") || text.lines().count() > 3 {
            let mut freq = Vec::new();
            let mut z_re = Vec::new();
            let mut z_im = Vec::new();
            for line in text.lines() {
                let toks: Vec<f64> = line
                    .split(|c: char| c == '\t' || c == ',' || c == ';' || c.is_whitespace())
                    .filter_map(|t| t.trim().parse::<f64>().ok())
                    .collect();
                if toks.len() >= 3 && toks[0] > 0.0 {
                    // Format: freq, |Z|, phase(deg) OR freq, Re(Z), Im(Z)
                    let lower = text.to_lowercase();
                    if lower.contains("phase") && !lower.contains("re(z)") {
                        let mag = toks[1];
                        let rad = toks[2].to_radians();
                        freq.push(toks[0]);
                        z_re.push(mag * rad.cos());
                        z_im.push(mag * rad.sin());
                    } else {
                        freq.push(toks[0]);
                        z_re.push(toks[1]);
                        z_im.push(toks[2]);
                    }
                }
            }
            if !freq.is_empty() {
                ds.freq_hz = Some(freq);
                ds.z_re_ohm = Some(z_re);
                ds.z_im_ohm = Some(z_im);
                ds.ensure_segments();
                return Ok(ds);
            }
        }
    }

    // Binary Thales `.ism` big-endian header: version (i16 BE), n_pts (i32 BE), then arrays of f64 BE
    if raw.len() >= 32 {
        let version = i16::from_be_bytes([raw[0], raw[1]]);
        if (1..=20).contains(&version) {
            let n_pts = i32::from_be_bytes([raw[2], raw[3], raw[4], raw[5]]) as usize;
            let needed = 6 + n_pts * 24;
            if n_pts > 0 && n_pts < 100_000 && raw.len() >= needed {
                let mut freq = Vec::with_capacity(n_pts);
                let mut z_re = Vec::with_capacity(n_pts);
                let mut z_im = Vec::with_capacity(n_pts);
                for k in 0..n_pts {
                    let (Some(f), Some(mag), Some(phase)) = (
                        read_f64_be(&raw, 6 + k * 8),
                        read_f64_be(&raw, 6 + n_pts * 8 + k * 8),
                        read_f64_be(&raw, 6 + 2 * n_pts * 8 + k * 8),
                    ) else {
                        break;
                    };
                    freq.push(f);
                    z_re.push(mag * phase.cos());
                    z_im.push(mag * phase.sin());
                }
                ds.freq_hz = Some(freq);
                ds.z_re_ohm = Some(z_re);
                ds.z_im_ohm = Some(z_im);
                ds.ensure_segments();
                return Ok(ds);
            }
        }
    }

    Err(ElectrochemError::Parse {
        format: "zahner_ism".to_string(),
        message: "Unrecognized Zahner .ism layout".to_string(),
    })
}

/// 8. Neware `.nda` / `.ndax` battery cycler files
pub fn read_neware_file(path: &Path) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let mut ds = init_dataset(path, "Neware BTS", "neware_nda")?;
    ds.metadata.technique = Technique::GCD;

    // `.ndax` is a ZIP archive containing Step.xml / data.ndc / CSV
    if raw.starts_with(b"PK\x03\x04") {
        ds.metadata.source_format = "neware_ndax".to_string();
        let cursor = std::io::Cursor::new(&raw);
        let mut archive = ZipArchive::new(cursor).map_err(|e| ElectrochemError::Parse {
            format: "neware_ndax".to_string(),
            message: e.to_string(),
        })?;
        for i in 0..archive.len() {
            let Ok(mut entry) = archive.by_index(i) else {
                continue;
            };
            let ename = entry.name().to_lowercase();
            if ename.ends_with(".csv") || ename.ends_with(".txt") {
                let mut tmp = Vec::new();
                entry.read_to_end(&mut tmp)?;
                let (txt, _) = decode_text_auto(&tmp, None);
                if parse_neware_text_into(&txt, &mut ds) {
                    ds.ensure_segments();
                    return Ok(ds);
                }
            } else if ename.ends_with(".ndc") {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                if parse_neware_binary_records(&buf, &mut ds) {
                    ds.ensure_segments();
                    return Ok(ds);
                }
            }
        }
    }

    // `.nda` native binary format (`NEWARE` magic or 86-byte record stream)
    if raw.starts_with(b"NEWARE") && parse_neware_binary_records(&raw, &mut ds) {
        ds.ensure_segments();
        return Ok(ds);
    }

    Err(ElectrochemError::Parse {
        format: "neware".to_string(),
        message: "Unable to parse Neware .nda/.ndax records".to_string(),
    })
}

fn parse_neware_text_into(text: &str, ds: &mut ElectrochemDataset) -> bool {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 2 {
        return false;
    }
    let sep = if lines[0].contains('\t') { '\t' } else { ',' };
    let headers: Vec<String> = lines[0].split(sep).map(|s| s.trim().to_string()).collect();
    let mut cols = vec![Vec::new(); headers.len()];
    for line in lines.iter().skip(1) {
        let toks: Vec<&str> = line.split(sep).map(str::trim).collect();
        if toks.len() >= headers.len() {
            for (i, t) in toks.iter().take(headers.len()).enumerate() {
                cols[i].push(t.parse::<f64>().unwrap_or(f64::NAN));
            }
        }
    }
    if cols.first().is_none_or(Vec::is_empty) {
        return false;
    }
    map_columns_into_dataset(&headers, cols, None, ds);
    true
}

fn parse_neware_binary_records(raw: &[u8], ds: &mut ElectrochemDataset) -> bool {
    // Standard Neware NDA v8+ / NDC binary record signature: 0x55 record marker (86-byte or 32-byte records)
    let mut pos = 0usize;
    let mut time_s = Vec::new();
    let mut e_we_v = Vec::new();
    let mut current_a = Vec::new();
    let mut charge_c = Vec::new();
    let mut segments = Vec::new();
    let mut last_step = u32::MAX;
    let mut seg_start = 0usize;

    // Look for Neware structured 86-byte records starting with 0x55 0x00
    while pos + 86 <= raw.len() {
        if raw[pos] == 0x55 && raw[pos + 1] == 0x00 {
            let step_id = raw[pos + 2] as u32;
            let status = raw[pos + 3];
            let (Some(t_raw), Some(v_raw), Some(i_raw), Some(q_raw)) = (
                read_u32_le(raw, pos + 8),
                read_i32_le(raw, pos + 12),
                read_i32_le(raw, pos + 16),
                read_i64_le(raw, pos + 24),
            ) else {
                break;
            };
            let t_ms = t_raw as f64;
            let v_01mv = v_raw as f64;
            let i_01ma = i_raw as f64;
            let q_mah = q_raw as f64 * 1e-6;
            let idx = time_s.len();
            if step_id != last_step {
                if idx > seg_start {
                    segments.push(SegmentIndex {
                        start_idx: seg_start,
                        end_idx: idx,
                        cycle_id: (segments.len() / 2 + 1) as u32,
                        phase: match status {
                            1 => SegmentPhase::Charge,
                            2 => SegmentPhase::Discharge,
                            _ => SegmentPhase::Rest,
                        },
                        step_id: last_step,
                    });
                }
                seg_start = idx;
                last_step = step_id;
            }
            time_s.push(t_ms * 1e-3);
            e_we_v.push(v_01mv * 1e-4);
            current_a.push(i_01ma * 1e-4);
            charge_c.push(q_mah * 3.6);
            pos += 86;
        } else {
            pos += 1;
        }
    }

    if time_s.is_empty() {
        return false;
    }
    if time_s.len() > seg_start {
        segments.push(SegmentIndex {
            start_idx: seg_start,
            end_idx: time_s.len(),
            cycle_id: (segments.len() / 2 + 1) as u32,
            phase: SegmentPhase::Unknown,
            step_id: last_step,
        });
    }
    ds.time_s = time_s;
    ds.e_we_v = e_we_v;
    ds.current_a = current_a;
    ds.charge_c = Some(charge_c);
    ds.segments = segments;
    true
}

/// 9. Arbin `.xlsx` / `.res`
pub fn read_arbin_file(path: &Path) -> Result<ElectrochemDataset> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ext == "xlsx" {
        return read_arbin_xlsx(path);
    }

    // Arbin `.res` (Jet DB or structured text/table export)
    let raw = fs::read(path)?;
    if !raw.starts_with(b"\x00\x01\x00\x00Standard Jet DB") {
        let mut ds = super::generic_text::read_delimited_text(path, None)?;
        ds.metadata.instrument = "Arbin Instruments".to_string();
        ds.metadata.source_format = "arbin_res".to_string();
        return Ok(ds);
    }

    Err(ElectrochemError::Parse {
        format: "arbin_res".to_string(),
        message: "Binary MS Jet .res requires exporting to Arbin .xlsx or CSV from MITS Pro"
            .to_string(),
    })
}

pub fn read_arbin_xlsx(path: &Path) -> Result<ElectrochemDataset> {
    let mut wb: Xlsx<_> = open_workbook(path).map_err(|e: calamine::XlsxError| ElectrochemError::Parse {
        format: "arbin_xlsx".to_string(),
        message: e.to_string(),
    })?;
    let sheet_names = wb.sheet_names().to_vec();

    // Detect Metrohm VIONIC / INTELLO `.xlsx` exports automatically before falling back to Arbin
    let mut is_intello = sheet_names.iter().any(|s| {
        let sl = s.to_lowercase();
        sl.contains("intello") || sl.contains("vionic") || sl.contains("metrohm")
    });
    let target_sheet = sheet_names
        .iter()
        .find(|s| s.to_lowercase().starts_with("channel"))
        .or_else(|| {
            sheet_names.iter().find(|s| {
                let sl = s.to_lowercase();
                sl.contains("data") || sl.contains("measurement") || sl.contains("scan")
            })
        })
        .or_else(|| sheet_names.iter().find(|s| !s.to_lowercase().contains("info")))
        .or_else(|| sheet_names.first())
        .cloned()
        .ok_or_else(|| ElectrochemError::Parse {
            format: "arbin_xlsx".to_string(),
            message: "No worksheet found in .xlsx".to_string(),
        })?;

    let range = wb.worksheet_range(&target_sheet).map_err(|e| ElectrochemError::Parse {
        format: "arbin_xlsx".to_string(),
        message: e.to_string(),
    })?;

    let all_rows: Vec<Vec<String>> = range
        .rows()
        .map(|r| r.iter().map(cell_to_string).collect())
        .collect();
    if all_rows.is_empty() {
        return Err(ElectrochemError::Parse {
            format: "arbin_xlsx".to_string(),
            message: "Empty worksheet".to_string(),
        });
    }

    // Scan first 15 rows for INTELLO/VIONIC metadata and the true table header row
    let mut header_row_idx = 0usize;
    let mut preamble_lines = Vec::new();
    for (r_idx, row) in all_rows.iter().take(15).enumerate() {
        let joined = row.join(" ");
        let jl = joined.to_lowercase();
        if jl.contains("intello")
            || jl.contains("vionic")
            || jl.contains("metrohm")
            || jl.contains("we(1).current")
            || jl.contains("we(1).potential")
        {
            is_intello = true;
        }
        let non_empty: Vec<&String> = row.iter().filter(|s| !s.is_empty()).collect();
        let has_col_kw = non_empty.len() >= 2
            && (jl.contains("potential")
                || jl.contains("voltage")
                || jl.contains("current")
                || jl.contains("time")
                || jl.contains("frequency")
                || jl.contains("z'"));
        if has_col_kw && non_empty.iter().all(|s| s.parse::<f64>().is_err()) {
            header_row_idx = r_idx;
            break;
        }
        preamble_lines.push(joined);
    }

    let headers: Vec<String> = all_rows[header_row_idx].clone();
    let mut cols = vec![Vec::new(); headers.len()];

    for row in range.rows().skip(header_row_idx + 1) {
        if row.is_empty() {
            continue;
        }
        let mut any_num = false;
        let mut vals = Vec::with_capacity(headers.len());
        for c in 0..headers.len() {
            let v = row.get(c).and_then(cell_to_f64).unwrap_or(f64::NAN);
            if v.is_finite() {
                any_num = true;
            }
            vals.push(v);
        }
        if any_num {
            for (c, v) in vals.into_iter().enumerate() {
                cols[c].push(v);
            }
        }
    }

    if is_intello {
        let mut ds = init_dataset(path, "Metrohm VIONIC (INTELLO)", "metrohm_intello_xlsx")?;
        let preamble = preamble_lines.join("\n");
        if !preamble.is_empty() {
            super::generic_text::extract_header_metadata(&preamble, &mut ds);
            ds.metadata.raw_header = Some(preamble);
        }
        map_columns_into_dataset(&headers, cols, None, &mut ds);
        finalize_metrohm_dataset(&mut ds);
        return Ok(ds);
    }

    let mut ds = init_dataset(path, "Arbin Instruments", "arbin_xlsx")?;
    ds.metadata.technique = Technique::GCD;
    map_columns_into_dataset(&headers, cols, None, &mut ds);
    ds.ensure_segments();
    super::biologic::infer_missing_params_from_signals(&mut ds);
    Ok(ds)
}

fn cell_to_string(c: &Data) -> String {
    match c {
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => f.to_string(),
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn cell_to_f64(c: &Data) -> Option<f64> {
    match c {
        Data::Float(f) => Some(*f),
        Data::Int(i) => Some(*i as f64),
        Data::String(s) => s.trim().replace(',', ".").parse::<f64>().ok(),
        _ => None,
    }
}

/// 10. Landt / LAND battery tester `.txt` / `.csv`
pub fn read_landt_file(path: &Path) -> Result<ElectrochemDataset> {
    let mut ds = super::generic_text::read_delimited_text(path, None)?;
    ds.metadata.instrument = "Landt Instruments".to_string();
    ds.metadata.source_format = "landt".to_string();
    if ds.metadata.technique == Technique::Generic {
        ds.metadata.technique = Technique::GCD;
    }
    super::biologic::infer_missing_params_from_signals(&mut ds);
    Ok(ds)
}

/// 11. Metrohm Autolab NOVA exported `.txt` / `.csv`.
///
/// Maps `Potential applied (V)`, `WE(1).Current (A)`, `Time (s)`, `Scan`, `Frequency (Hz)`, `Z' (Ω)`, `-Z'' (Ω)`.
pub fn read_metrohm_nova_text(path: &Path) -> Result<ElectrochemDataset> {
    let mut ds = super::generic_text::read_delimited_text(path, None)?;
    ds.metadata.instrument = "Metrohm Autolab (NOVA)".to_string();
    ds.metadata.source_format = "metrohm_nova_text".to_string();
    finalize_metrohm_dataset(&mut ds);
    Ok(ds)
}

/// 12. Metrohm VIONIC / INTELLO exported `.csv` / `.txt` / `.xlsx`
pub fn read_metrohm_intello_file(path: &Path) -> Result<ElectrochemDataset> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ext == "xlsx" {
        return read_arbin_xlsx(path);
    }
    let mut ds = super::generic_text::read_delimited_text(path, None)?;
    ds.metadata.instrument = "Metrohm VIONIC (INTELLO)".to_string();
    ds.metadata.source_format = "metrohm_intello_csv".to_string();
    finalize_metrohm_dataset(&mut ds);
    Ok(ds)
}

/// 13. Metrohm DropSens (DropView 8400M) exported `.txt` / `.csv`
pub fn read_metrohm_dropsens(path: &Path) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let (text, _) = decode_text_auto(&raw, None);
    let mut ds = super::generic_text::read_delimited_text(path, None)?;
    ds.metadata.instrument = "Metrohm DropSens (DropView 8400M)".to_string();
    ds.metadata.source_format = "metrohm_dropsens".to_string();

    // Parse DropView 8400M metadata preamble (Scan rate, E begin, E end, Technique)
    static RE_DS_SR: OnceLock<Regex> = OnceLock::new();
    let re_sr = RE_DS_SR.get_or_init(|| {
        Regex::new(r"(?i)Scan\s*rate\s*[:=]\s*([-+]?\d+(?:[.,]\d+)?)\s*(m?V/s)")
            .expect("static regex: RE_DS_SR")
    });
    if let Some(cap) = re_sr.captures(&text) {
        if let Ok(v) = cap[1].replace(',', ".").parse::<f64>() {
            let is_mv = cap[2].to_lowercase().starts_with("mv");
            ds.metadata.scan_rate_v_s = Some(if is_mv { v * 1e-3 } else { v });
            ds.metadata
                .param_sources
                .insert("scan_rate_v_s".to_string(), crate::ir::ParamSource::NativeHeader);
        }
    }
    static RE_DS_EB: OnceLock<Regex> = OnceLock::new();
    static RE_DS_EE: OnceLock<Regex> = OnceLock::new();
    let re_eb = RE_DS_EB.get_or_init(|| {
        Regex::new(r"(?i)E\s*(?:begin|start|min)\s*[:=]\s*([-+]?\d+(?:[.,]\d+)?)\s*(m?V)?")
            .expect("static regex: RE_DS_EB")
    });
    let re_ee = RE_DS_EE.get_or_init(|| {
        Regex::new(r"(?i)E\s*(?:end|vertex|max)\s*[:=]\s*([-+]?\d+(?:[.,]\d+)?)\s*(m?V)?")
            .expect("static regex: RE_DS_EE")
    });
    if let (Some(c1), Some(c2)) = (re_eb.captures(&text), re_ee.captures(&text)) {
        if let (Ok(v1), Ok(v2)) = (
            c1[1].replace(',', ".").parse::<f64>(),
            c2[1].replace(',', ".").parse::<f64>(),
        ) {
            let s1 = if c1
                .get(2)
                .is_some_and(|m| m.as_str().to_lowercase() == "mv")
            {
                1e-3
            } else {
                1.0
            };
            let s2 = if c2
                .get(2)
                .is_some_and(|m| m.as_str().to_lowercase() == "mv")
            {
                1e-3
            } else {
                1.0
            };
            let a = v1 * s1;
            let b = v2 * s2;
            ds.metadata.potential_min_v = Some(a.min(b));
            ds.metadata.potential_max_v = Some(a.max(b));
            ds.metadata.param_sources.insert(
                "potential_window".to_string(),
                crate::ir::ParamSource::NativeHeader,
            );
        }
    }
    finalize_metrohm_dataset(&mut ds);
    Ok(ds)
}
