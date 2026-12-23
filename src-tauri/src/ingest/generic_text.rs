use encoding_rs::{GBK, SHIFT_JIS, UTF_8, WINDOWS_1252};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use crate::error::{ElectrochemError, Result};
use crate::ir::units::{
    charge_scale_to_coulombs, current_scale_to_amps, potential_scale_to_volts,
    time_scale_to_seconds,
};
use crate::ir::{sha256_file, ElectrochemDataset, Technique};

/// Reusable custom format mapping profile (YAML / JSON preset) for the Custom Format Wizard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomImportProfile {
    pub profile_name: String,
    pub delimiter: Option<String>,
    pub decimal_separator: Option<char>,
    pub encoding: Option<String>,
    pub skip_lines: Option<usize>,
    pub has_header: bool,
    pub hdf5_group_path: Option<String>,
    /// Canonical field name -> column header name or 0-based numeric index string
    pub column_mapping: BTreeMap<String, String>,
    /// Canonical field name -> scale multiplier to SI units
    pub unit_scales: BTreeMap<String, f64>,
    pub technique_override: Option<Technique>,
    pub active_mass_g: Option<f64>,
    pub electrode_area_cm2: Option<f64>,
    pub scan_rate_v_s: Option<f64>,
}

impl Default for CustomImportProfile {
    fn default() -> Self {
        Self {
            profile_name: "Default".to_string(),
            delimiter: None,
            decimal_separator: None,
            encoding: None,
            skip_lines: None,
            has_header: true,
            hdf5_group_path: None,
            column_mapping: BTreeMap::new(),
            unit_scales: BTreeMap::new(),
            technique_override: None,
            active_mass_g: None,
            electrode_area_cm2: None,
            scan_rate_v_s: None,
        }
    }
}

impl CustomImportProfile {
    pub fn to_yaml(&self) -> Result<String> {
        serde_yaml_ng::to_string(self).map_err(|e| ElectrochemError::Serialization(e.to_string()))
    }

    pub fn from_yaml(yaml: &str) -> Result<Self> {
        serde_yaml_ng::from_str(yaml).map_err(|e| ElectrochemError::Serialization(e.to_string()))
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| ElectrochemError::Serialization(e.to_string()))
    }

    pub fn from_json(json: &str) -> Result<Self> {
        serde_json::from_str(json).map_err(|e| ElectrochemError::Serialization(e.to_string()))
    }
}

/// Auto-detect text encoding supporting UTF-8, UTF-8-BOM, Latin-1 (Windows-1252), Shift-JIS, and GBK.
pub fn decode_text_auto(raw: &[u8], forced_encoding: Option<&str>) -> (String, &'static str) {
    if let Some(enc) = forced_encoding {
        match enc.to_lowercase().as_str() {
            "utf-8" | "utf8" | "utf-8-bom" => {
                let slice = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
                let (cow, _, _) = UTF_8.decode(slice);
                return (cow.into_owned(), "utf-8");
            }
            "shift-jis" | "shift_jis" | "sjis" => {
                let (cow, _, _) = SHIFT_JIS.decode(raw);
                return (cow.into_owned(), "shift-jis");
            }
            "gbk" | "gb2312" | "gb18030" => {
                let (cow, _, _) = GBK.decode(raw);
                return (cow.into_owned(), "gbk");
            }
            "latin1" | "latin-1" | "windows-1252" | "cp1252" => {
                let (cow, _, _) = WINDOWS_1252.decode(raw);
                return (cow.into_owned(), "windows-1252");
            }
            _ => {}
        }
    }

    if let Some(stripped) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(stripped) {
            return (s.to_string(), "utf-8-bom");
        }
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        return (s.to_string(), "utf-8");
    }

    // Score Shift-JIS vs GBK vs Windows-1252 on non-ASCII bytes
    let sample = &raw[..raw.len().min(32_768)];
    let (sjis_text, _, sjis_err) = SHIFT_JIS.decode(sample);
    let (gbk_text, _, gbk_err) = GBK.decode(sample);

    let sjis_kana = sjis_text
        .chars()
        .filter(|&c| ('\u{3040}'..='\u{30FF}').contains(&c))
        .count();
    let gbk_cjk = gbk_text
        .chars()
        .filter(|&c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
        .count();

    if !sjis_err && sjis_kana >= 2 {
        let (cow, _, _) = SHIFT_JIS.decode(raw);
        return (cow.into_owned(), "shift-jis");
    }
    if !gbk_err && gbk_cjk >= 2 {
        let (cow, _, _) = GBK.decode(raw);
        return (cow.into_owned(), "gbk");
    }

    let (cow, _, _) = WINDOWS_1252.decode(raw);
    (cow.into_owned(), "windows-1252")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    Tab,
    Comma,
    Semicolon,
    Whitespace,
}

impl Delimiter {
    fn from_str_opt(s: &str) -> Self {
        match s {
            "\t" | "tab" => Self::Tab,
            "," | "comma" => Self::Comma,
            ";" | "semicolon" => Self::Semicolon,
            _ => Self::Whitespace,
        }
    }

    pub fn split_line(self, line: &str) -> Vec<&str> {
        match self {
            Self::Tab => line.split('\t').map(str::trim).collect(),
            Self::Comma => line.split(',').map(str::trim).collect(),
            Self::Semicolon => line.split(';').map(str::trim).collect(),
            Self::Whitespace => line.split_whitespace().collect(),
        }
    }
}

fn is_numeric_token(tok: &str, decimal: char) -> bool {
    let t = tok.trim();
    if t.is_empty() {
        return false;
    }
    if decimal == ',' {
        t.replace(',', ".").parse::<f64>().is_ok()
    } else {
        t.parse::<f64>().is_ok()
    }
}

fn parse_float(tok: &str, decimal: char) -> Option<f64> {
    let t = tok.trim();
    if t.is_empty() {
        return None;
    }
    if decimal == ',' {
        t.replace(',', ".").parse::<f64>().ok()
    } else {
        t.parse::<f64>().ok()
    }
}

fn detect_delimiter(line: &str) -> Delimiter {
    let tabs = line.matches('\t').count();
    let semis = line.matches(';').count();
    let commas = line.matches(',').count();
    if tabs >= 1 {
        Delimiter::Tab
    } else if semis >= 1 {
        Delimiter::Semicolon
    } else if commas >= 1 {
        Delimiter::Comma
    } else {
        Delimiter::Whitespace
    }
}

fn detect_decimal(sample_lines: &[&str], delim: Delimiter) -> char {
    if delim == Delimiter::Comma {
        return '.';
    }
    static RE_EU: OnceLock<Regex> = OnceLock::new();
    let re_eu = RE_EU.get_or_init(|| {
        Regex::new(r"^[+-]?\d+,\d+(?:[eE][+-]?\d+)?$").expect("static regex: RE_EU")
    });
    let mut eu_hits = 0usize;
    let mut dot_hits = 0usize;
    for line in sample_lines.iter().take(10) {
        for tok in delim.split_line(line) {
            if re_eu.is_match(tok) {
                eu_hits += 1;
            } else if tok.contains('.') && tok.parse::<f64>().is_ok() {
                dot_hits += 1;
            }
        }
    }
    if eu_hits > dot_hits && eu_hits >= 2 {
        ','
    } else {
        '.'
    }
}

/// Preview first N lines & inferred headers for the Custom Format Mapping Wizard UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextPreview {
    pub detected_encoding: String,
    pub detected_delimiter: String,
    pub detected_decimal: char,
    pub suggested_skip_lines: usize,
    pub headers: Vec<String>,
    pub sample_rows: Vec<Vec<String>>,
    pub raw_lines: Vec<String>,
}

pub fn inspect_text_file(path: &Path) -> Result<TextPreview> {
    let raw = fs::read(path)?;
    let sample_bytes = &raw[..raw.len().min(65536)];
    let (text, enc) = decode_text_auto(sample_bytes, None);
    let lines: Vec<&str> = text.lines().take(60).collect();

    let (skip, delim, decimal, headers) = detect_table_structure(&lines);
    let data_start = if headers.is_empty() { skip } else { skip + 1 };
    let sample_rows: Vec<Vec<String>> = lines
        .iter()
        .skip(data_start)
        .filter(|l| !l.trim().is_empty())
        .take(8)
        .map(|l| delim.split_line(l).into_iter().map(String::from).collect())
        .collect();

    let delim_str = match delim {
        Delimiter::Tab => "\t",
        Delimiter::Comma => ",",
        Delimiter::Semicolon => ";",
        Delimiter::Whitespace => "whitespace",
    };

    Ok(TextPreview {
        detected_encoding: enc.to_string(),
        detected_delimiter: delim_str.to_string(),
        detected_decimal: decimal,
        suggested_skip_lines: skip,
        headers,
        sample_rows,
        raw_lines: lines.iter().take(25).map(|s| (*s).to_string()).collect(),
    })
}

fn detect_table_structure(lines: &[&str]) -> (usize, Delimiter, char, Vec<String>) {
    static RE_NB: OnceLock<Regex> = OnceLock::new();
    let re_nb = RE_NB.get_or_init(|| {
        Regex::new(r"(?i)Nb\s+header\s+lines\s*:\s*(\d+)").expect("static regex: RE_NB")
    });
    for line in lines.iter().take(50) {
        if let Some(cap) = re_nb.captures(line) {
            if let Ok(nb) = cap[1].parse::<usize>() {
                if nb >= 1 && nb <= lines.len() {
                    let mut hdr_idx = nb - 1;
                    while hdr_idx + 1 < lines.len() && lines[hdr_idx].trim().is_empty() {
                        hdr_idx += 1;
                    }
                    let delim = detect_delimiter(lines[hdr_idx]);
                    let dec = detect_decimal(&lines[(hdr_idx + 1).min(lines.len())..], delim);
                    let headers = delim
                        .split_line(lines[hdr_idx])
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect();
                    return (hdr_idx, delim, dec, headers);
                }
            }
        }
    }

    // Generic heuristic: find first row with >=2 numeric tokens, check if previous non-empty non-comment row is header
    for i in 0..lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        let delim = detect_delimiter(trimmed);
        let dec = detect_decimal(&lines[i..], delim);
        let toks = delim.split_line(trimmed);
        let numeric_cnt = toks.iter().filter(|t| is_numeric_token(t, dec)).count();
        if toks.len() >= 2 && numeric_cnt >= 2 && numeric_cnt * 2 >= toks.len() {
            // Check previous line for header (or Origin 3-row header: Long Name / Units / Comments)
            if i > 0 {
                // Skip back past Origin Units/Comments lines if present
                let mut hdr_row = i - 1;
                while hdr_row > 0 && lines[hdr_row].trim().is_empty() {
                    hdr_row -= 1;
                }
                let prev_trimmed = lines[hdr_row].trim();
                let prev_toks = delim.split_line(prev_trimmed);
                let prev_num = prev_toks.iter().filter(|t| is_numeric_token(t, dec)).count();
                if prev_toks.len() >= 2 && prev_num == 0 && !prev_trimmed.starts_with('#') {
                    // Check for Origin 3-row header pattern: Long Name + Units + Comments
                    if hdr_row >= 2 {
                        let r_long = delim.split_line(lines[hdr_row - 2].trim());
                        let r_unit = delim.split_line(lines[hdr_row - 1].trim());
                        let r_comm = delim.split_line(lines[hdr_row].trim());
                        let looks_origin_units = r_unit.iter().any(|u| {
                            let ul = u.to_lowercase();
                            ul == "v" || ul == "s" || ul == "a" || ul == "ma" || ul == "ohm" || ul == "hz"
                        });
                        if r_long.len() == toks.len()
                            && r_unit.len() == toks.len()
                            && r_comm.len() <= toks.len()
                            && looks_origin_units
                        {
                            let merged: Vec<String> = r_long
                                .iter()
                                .zip(r_unit.iter())
                                .map(|(n, u)| {
                                    if u.is_empty() {
                                        (*n).to_string()
                                    } else {
                                        format!("{n}/{u}")
                                    }
                                })
                                .collect();
                            return (hdr_row, delim, dec, merged);
                        }
                    }
                    return (
                        hdr_row,
                        delim,
                        dec,
                        prev_toks.into_iter().map(String::from).collect(),
                    );
                }
            }
            // Headerless numeric table
            let headers = (0..toks.len()).map(|c| format!("col_{c}")).collect();
            return (i, delim, dec, headers);
        }
    }

    (0, Delimiter::Comma, '.', Vec::new())
}

/// Read generic `.txt` / `.csv` / `.tsv` / `.mpt` with optional `CustomImportProfile`.
pub fn read_delimited_text(
    path: &Path,
    profile: Option<&CustomImportProfile>,
) -> Result<ElectrochemDataset> {
    let raw = fs::read(path)?;
    let forced_enc = profile.and_then(|p| p.encoding.as_deref());
    let (text, enc_used) = decode_text_auto(&raw, forced_enc);
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Err(ElectrochemError::Parse {
            format: "text".to_string(),
            message: "Empty file".to_string(),
        });
    }

    let (auto_skip, auto_delim, auto_dec, auto_headers) = detect_table_structure(&lines);
    let delim = profile
        .and_then(|p| p.delimiter.as_deref())
        .map(Delimiter::from_str_opt)
        .unwrap_or(auto_delim);
    let decimal = profile
        .and_then(|p| p.decimal_separator)
        .unwrap_or(auto_dec);
    let skip = profile.and_then(|p| p.skip_lines).unwrap_or(auto_skip);
    let has_header = profile.is_none_or(|p| p.has_header);

    let (headers, data_start) = if has_header && profile.is_none() && !auto_headers.is_empty() {
        let is_headerless = auto_headers.first().is_some_and(|h| h == "col_0");
        if is_headerless {
            (auto_headers, skip)
        } else {
            (auto_headers, skip + 1)
        }
    } else if has_header && skip < lines.len() {
        let hdrs: Vec<String> = delim
            .split_line(lines[skip])
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        (hdrs, skip + 1)
    } else {
        let first_len = lines
            .get(skip)
            .map_or(0, |l| delim.split_line(l).len());
        ((0..first_len).map(|i| format!("col_{i}")).collect(), skip)
    };

    let n_cols = headers.len();
    if n_cols == 0 {
        return Err(ElectrochemError::Parse {
            format: "text".to_string(),
            message: "Could not detect columns in delimited text file".to_string(),
        });
    }

    let mut cols: Vec<Vec<f64>> = vec![Vec::new(); n_cols];
    for line in lines.iter().skip(data_start) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let toks = delim.split_line(trimmed);
        if toks.len() < n_cols.min(2) {
            continue;
        }
        let mut parsed = Vec::with_capacity(n_cols);
        let mut valid_any = false;
        for c in 0..n_cols {
            let v = toks
                .get(c)
                .and_then(|t| parse_float(t, decimal))
                .unwrap_or(f64::NAN);
            if v.is_finite() {
                valid_any = true;
            }
            parsed.push(v);
        }
        if valid_any {
            for (c, v) in parsed.into_iter().enumerate() {
                cols[c].push(v);
            }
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
        .unwrap_or("dataset.txt")
        .to_string();

    let mut ds = ElectrochemDataset::new(id, name);
    ds.source_path = Some(path.to_string_lossy().to_string());
    ds.metadata.source_format = "delimited_text".to_string();
    ds.metadata.source_sha256 = sha256_file(path)?;
    ds.metadata.extra.insert("encoding".to_string(), enc_used.to_string());

    // Extract metadata from preamble header lines
    if skip > 0 {
        let header_block = lines[..skip.min(lines.len())].join("\n");
        extract_header_metadata(&header_block, &mut ds);
        ds.metadata.raw_header = Some(header_block);
    }

    // Map columns using profile overrides or intelligent auto-matching
    map_columns_into_dataset(&headers, cols, profile, &mut ds);

    if let Some(p) = profile {
        if let Some(t) = p.technique_override {
            ds.metadata.technique = t;
        }
        if let Some(m) = p.active_mass_g {
            ds.metadata.active_mass_g = Some(m);
        }
        if let Some(a) = p.electrode_area_cm2 {
            ds.metadata.electrode_area_cm2 = Some(a);
        }
        if let Some(sr) = p.scan_rate_v_s {
            ds.metadata.scan_rate_v_s = Some(sr);
        }
    }

    if ds.z_re_ohm.is_some() && ds.z_im_ohm.is_some() && ds.metadata.technique == Technique::Generic {
        ds.metadata.technique = Technique::PEIS;
    }
    ds.ensure_segments();
    Ok(ds)
}

pub fn extract_header_metadata(header_text: &str, ds: &mut ElectrochemDataset) {
    let detected_tech = Technique::detect_from_text(header_text);
    if detected_tech != Technique::Generic {
        ds.metadata.technique = detected_tech;
    }

    static RE_MASS: OnceLock<Regex> = OnceLock::new();
    let re_mass = RE_MASS.get_or_init(|| {
        Regex::new(r"(?i)(?:characteristic\s+mass|active\s+mass|mass)\s*[:=]\s*([\d.]+)\s*(m?g)")
            .expect("static regex: RE_MASS")
    });
    if let Some(cap) = re_mass.captures(header_text) {
        if let Ok(v) = cap[1].parse::<f64>() {
            let unit = cap[2].to_lowercase();
            ds.metadata.active_mass_g = Some(if unit == "mg" { v * 1e-3 } else { v });
        }
    }

    static RE_AREA: OnceLock<Regex> = OnceLock::new();
    let re_area = RE_AREA.get_or_init(|| {
        Regex::new(r"(?i)(?:electrode\s+surface\s+area|area)\s*[:=]\s*([\d.]+)\s*cm")
            .expect("static regex: RE_AREA")
    });
    if let Some(cap) = re_area.captures(header_text) {
        if let Ok(v) = cap[1].parse::<f64>() {
            ds.metadata.electrode_area_cm2 = Some(v);
        }
    }

    static RE_SR: OnceLock<Regex> = OnceLock::new();
    let re_sr = RE_SR.get_or_init(|| {
        Regex::new(r"(?i)(?:dE/dt|scan[\s_]*rate)\s*[:=\t ]+([-+]?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?)\s*(m?V/s)?")
            .expect("static regex: RE_SR")
    });
    for line in header_text.lines() {
        if line.to_lowercase().contains("unit") {
            continue;
        }
        if let Some(cap) = re_sr.captures(line) {
            if let Ok(v) = cap[1].parse::<f64>() {
                if v > 0.0 {
                    let is_mv = cap
                        .get(2)
                        .is_some_and(|m| m.as_str().to_lowercase().starts_with("mv"))
                        || (cap.get(2).is_none() && v > 1.0);
                    ds.metadata.scan_rate_v_s = Some(if is_mv { v * 1e-3 } else { v });
                    break;
                }
            }
        }
    }

    static RE_CURR: OnceLock<Regex> = OnceLock::new();
    let re_curr = RE_CURR.get_or_init(|| {
        Regex::new(r"(?i)(?:ctrl1_val|applied\s+current)\s*[:=\t ]+([-+]?\d+(?:\.\d+)?)\s*(m?A)?")
            .expect("static regex: RE_CURR")
    });
    if let Some(cap) = re_curr.captures(header_text) {
        if let Ok(v) = cap[1].parse::<f64>() {
            let is_ma = cap
                .get(2)
                .is_none_or(|m| m.as_str().to_lowercase().starts_with("ma"));
            ds.metadata.applied_current_a = Some(if is_ma { v * 1e-3 } else { v });
        }
    }
}

pub fn map_columns_into_dataset(
    headers: &[String],
    cols: Vec<Vec<f64>>,
    profile: Option<&CustomImportProfile>,
    ds: &mut ElectrochemDataset,
) {
    let mut assigned = vec![false; headers.len()];

    // 1. Apply explicit custom profile column mapping if provided
    if let Some(prof) = profile {
        for (canon, spec) in &prof.column_mapping {
            let col_idx = spec
                .parse::<usize>()
                .ok()
                .filter(|&i| i < headers.len())
                .or_else(|| {
                    headers
                        .iter()
                        .position(|h| h.eq_ignore_ascii_case(spec.trim()))
                });
            if let Some(idx) = col_idx {
                let scale = prof.unit_scales.get(canon).copied().unwrap_or(1.0);
                let data: Vec<f64> = cols[idx].iter().map(|v| v * scale).collect();
                assign_canonical(ds, canon, data);
                assigned[idx] = true;
            }
        }
    }

    // 2. Intelligent auto-matching for unassigned columns
    for (idx, hdr) in headers.iter().enumerate() {
        if assigned[idx] {
            continue;
        }
        let h = hdr.trim();
        let hl = h.to_lowercase();
        let data = &cols[idx];

        if ds.time_s.is_empty()
            && (hl == "time"
                || hl == "t"
                || hl.starts_with("time/")
                || hl.starts_with("time(")
                || hl.starts_with("time ")
                || hl.starts_with("time[")
                || hl == "time_s"
                || hl == "t/s"
                || hl.contains("test_time")
                || hl.contains("testtime"))
        {
            let s = time_scale_to_seconds(h);
            ds.time_s = data.iter().map(|v| v * s).collect();
        } else if ds.freq_hz.is_none()
            && (hl == "freq" || hl.starts_with("freq") || hl.contains("frequency"))
        {
            ds.freq_hz = Some(data.clone());
        } else if ds.z_re_ohm.is_none()
            && (hl.contains("re(z)")
                || hl == "z_re_ohm"
                || hl == "z'"
                || hl.starts_with("z'(")
                || hl.starts_with("z' ")
                || hl.starts_with("z'[")
                || hl.contains("zreal")
                || hl == "zre"
                || hl == "z_re")
        {
            ds.z_re_ohm = Some(data.clone());
        } else if ds.z_im_ohm.is_none()
            && (hl.contains("-im(z)")
                || hl == "neg_z_im_ohm"
                || hl.contains("-z''")
                || hl.contains("-z\""))
        {
            ds.z_im_ohm = Some(data.iter().map(|v| -*v).collect());
        } else if ds.z_im_ohm.is_none()
            && (hl.contains("im(z)")
                || hl == "z_im_ohm"
                || hl == "z''"
                || hl.starts_with("z''(")
                || hl.starts_with("z'' ")
                || hl.starts_with("z''[")
                || hl.contains("zimag")
                || hl == "zim"
                || hl == "z_im")
        {
            ds.z_im_ohm = Some(data.clone());
        } else if ds.r_we_ohm.is_none()
            && (hl.contains("rwe") || hl == "r_we_ohm" || hl.contains("internal_resistance"))
        {
            ds.r_we_ohm = Some(data.clone());
        } else if ds.e_ce_v.is_none()
            && (hl.contains("ece") || hl == "e_ce_v")
            && !hl.contains("ewe")
        {
            let s = potential_scale_to_volts(h);
            ds.e_ce_v = Some(data.iter().map(|v| v * s).collect());
        } else if ds.e_we_v.is_empty()
            && (hl.contains("ewe")
                || hl == "e_we_v"
                || hl == "vf"
                || hl == "e"
                || hl.starts_with("e (")
                || hl.starts_with("e(")
                || hl.starts_with("e[")
                || hl.starts_with("e [")
                || hl == "v"
                || hl.contains("voltage")
                || hl.contains("potential"))
            && !hl.contains("rwe")
            && !hl.contains("thd")
        {
            let s = potential_scale_to_volts(h);
            ds.e_we_v = data.iter().map(|v| v * s).collect();
        } else if ds.current_a.is_empty()
            && (hl.starts_with("i/")
                || hl.starts_with("<i")
                || hl == "i"
                || hl.starts_with("i (")
                || hl.starts_with("i(")
                || hl.starts_with("i[")
                || hl.starts_with("i [")
                || hl == "im"
                || hl == "current_a"
                || hl.contains("current"))
            && !hl.contains("range")
            && !hl.contains("thd")
        {
            let s = current_scale_to_amps(h);
            ds.current_a = data.iter().map(|v| v * s).collect();
        } else if ds.charge_c.is_none()
            && (hl == "charge_c"
                || hl.contains("(q-qo)")
                || hl.contains("q charge/discharge")
                || hl.contains("capacity")
                || hl == "q/c")
        {
            let s = charge_scale_to_coulombs(h);
            ds.charge_c = Some(data.iter().map(|v| v * s).collect());
        } else if ds.temp_k.is_none() && (hl == "temp_k" || hl.starts_with("temp")) {
            let is_c = hl.contains("/c") || hl.contains("°c") || hl.contains("(c)");
            ds.temp_k = Some(
                data.iter()
                    .map(|v| if is_c { v + 273.15 } else { *v })
                    .collect(),
            );
        } else if hl == "scan" || hl == "cycle" || hl == "scan number" || hl == "cycle_number" {
            ds.extra_columns
                .insert("cycle_number".to_string(), data.clone());
        } else {
            ds.extra_columns.insert(h.to_string(), data.clone());
        }
    }

    // Fallback for generic 2-column headerless files (`col_0`, `col_1`)
    if ds.e_we_v.is_empty() && ds.current_a.is_empty() && cols.len() >= 2 {
        ds.e_we_v = cols[0].clone();
        ds.current_a = cols[1].clone();
    }
}

fn assign_canonical(ds: &mut ElectrochemDataset, canon: &str, data: Vec<f64>) {
    match canon {
        "time_s" => ds.time_s = data,
        "e_we_v" => ds.e_we_v = data,
        "e_ce_v" => ds.e_ce_v = Some(data),
        "current_a" => ds.current_a = data,
        "charge_c" => ds.charge_c = Some(data),
        "freq_hz" => ds.freq_hz = Some(data),
        "z_re_ohm" => ds.z_re_ohm = Some(data),
        "z_im_ohm" => ds.z_im_ohm = Some(data),
        "neg_z_im_ohm" => ds.z_im_ohm = Some(data.into_iter().map(|v| -v).collect()),
        "r_we_ohm" => ds.r_we_ohm = Some(data),
        "temp_k" => ds.temp_k = Some(data),
        other => {
            ds.extra_columns.insert(other.to_string(), data);
        }
    }
}
