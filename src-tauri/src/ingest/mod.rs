pub mod biologic;
pub mod generic_text;
pub mod scientific;
pub mod vendors;

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::error::{ElectrochemError, Result};
use crate::ingest::biologic::MPR_MAGIC_PREFIX;
use crate::ingest::generic_text::CustomImportProfile;
use crate::ir::ElectrochemDataset;

/// Pluggable Hub-and-Spoke reader trait.
/// Every format reader normalizes raw instrument files directly into the canonical `ElectrochemDataset` IR.
pub trait DataReader: Send + Sync {
    fn name(&self) -> &'static str;
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool;
    fn read(&self, path: &Path) -> Result<ElectrochemDataset>;
}

struct BioLogicReader;
impl DataReader for BioLogicReader {
    fn name(&self) -> &'static str {
        "biologic"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        let ext = ext_lower(path);
        magic.starts_with(MPR_MAGIC_PREFIX)
            || magic.starts_with(b"EC-LAB SETTING FILE")
            || magic.starts_with(b"EC-Lab ASCII FILE")
            || magic.starts_with(b"EC-Lab LOG FILE")
            || matches!(ext.as_str(), "mpr" | "mps" | "mpt" | "mpl")
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        biologic::read_biologic_file(path)
    }
}

struct Hdf5Reader;
impl DataReader for Hdf5Reader {
    fn name(&self) -> &'static str {
        "hdf5"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        let ext = ext_lower(path);
        (magic.starts_with(b"\x89HDF\r\n\x1a\n") && ext != "nc")
            || matches!(ext.as_str(), "h5" | "hdf5")
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        scientific::read_hdf5_file(path, None)
    }
}

struct ParquetReader;
impl DataReader for ParquetReader {
    fn name(&self) -> &'static str {
        "parquet"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        magic.starts_with(b"PAR1") || ext_lower(path) == "parquet"
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        scientific::read_parquet_file(path)
    }
}

struct NetCdfReader;
impl DataReader for NetCdfReader {
    fn name(&self) -> &'static str {
        "netcdf"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        magic.starts_with(b"CDF\x01") || magic.starts_with(b"CDF\x02") || ext_lower(path) == "nc"
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        scientific::read_netcdf_file(path)
    }
}

struct GamryReader;
impl DataReader for GamryReader {
    fn name(&self) -> &'static str {
        "gamry"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        magic.starts_with(b"EXPLAIN") || ext_lower(path) == "dta"
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_gamry_dta(path)
    }
}

struct ZViewReader;
impl DataReader for ZViewReader {
    fn name(&self) -> &'static str {
        "zview"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        let ext = ext_lower(path);
        let head = String::from_utf8_lossy(magic);
        head.contains("ZPlot") || matches!(ext.as_str(), "z" | "z60")
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_zview_file(path)
    }
}

struct PalmSensReader;
impl DataReader for PalmSensReader {
    fn name(&self) -> &'static str {
        "palmsens"
    }
    fn can_read(&self, path: &Path, _magic: &[u8]) -> bool {
        ext_lower(path) == "pssession"
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_palmsens_pssession(path)
    }
}

struct AutolabReader;
impl DataReader for AutolabReader {
    fn name(&self) -> &'static str {
        "autolab"
    }
    fn can_read(&self, path: &Path, _magic: &[u8]) -> bool {
        ext_lower(path) == "nox"
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_autolab_nox(path)
    }
}

struct IviumReader;
impl DataReader for IviumReader {
    fn name(&self) -> &'static str {
        "ivium"
    }
    fn can_read(&self, path: &Path, _magic: &[u8]) -> bool {
        ext_lower(path) == "idf"
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_ivium_idf(path)
    }
}

struct ZahnerReader;
impl DataReader for ZahnerReader {
    fn name(&self) -> &'static str {
        "zahner"
    }
    fn can_read(&self, path: &Path, _magic: &[u8]) -> bool {
        ext_lower(path) == "ism"
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_zahner_ism(path)
    }
}

struct NewareReader;
impl DataReader for NewareReader {
    fn name(&self) -> &'static str {
        "neware"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        magic.starts_with(b"NEWARE") || matches!(ext_lower(path).as_str(), "nda" | "ndax")
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_neware_file(path)
    }
}

struct ArbinReader;
impl DataReader for ArbinReader {
    fn name(&self) -> &'static str {
        "arbin"
    }
    fn can_read(&self, path: &Path, _magic: &[u8]) -> bool {
        matches!(ext_lower(path).as_str(), "res" | "xlsx")
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_arbin_file(path)
    }
}

struct ChiReader;
impl DataReader for ChiReader {
    fn name(&self) -> &'static str {
        "chi"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        let ext = ext_lower(path);
        if ext == "bin" {
            return true;
        }
        let head = String::from_utf8_lossy(magic);
        (ext == "txt" || ext == "csv")
            && (head.contains("Init E (V)") || head.contains("CHI") || head.contains("Potential/V, Current/A"))
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_chi_file(path)
    }
}

struct MetrohmIntelloReader;
impl DataReader for MetrohmIntelloReader {
    fn name(&self) -> &'static str {
        "metrohm_intello"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        let ext = ext_lower(path);
        let head = String::from_utf8_lossy(magic).to_lowercase();
        matches!(ext.as_str(), "csv" | "txt" | "tsv")
            && (head.contains("intello")
                || head.contains("vionic")
                || (head.contains("metrohm") && (head.contains("we(1).") || head.contains("[v]"))))
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_metrohm_intello_file(path)
    }
}

struct MetrohmDropSensReader;
impl DataReader for MetrohmDropSensReader {
    fn name(&self) -> &'static str {
        "metrohm_dropsens"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        let ext = ext_lower(path);
        let head = String::from_utf8_lossy(magic).to_lowercase();
        matches!(ext.as_str(), "txt" | "csv" | "tsv")
            && (head.contains("dropview") || head.contains("dropsens") || head.contains("8400m"))
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_metrohm_dropsens(path)
    }
}

struct MetrohmNovaTextReader;
impl DataReader for MetrohmNovaTextReader {
    fn name(&self) -> &'static str {
        "metrohm_nova_text"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        let ext = ext_lower(path);
        let head = String::from_utf8_lossy(magic).to_lowercase();
        matches!(ext.as_str(), "txt" | "csv" | "tsv")
            && (head.contains("potential applied (v)")
                || head.contains("we(1).current (a)")
                || head.contains("we(1).potential (v)")
                || (head.contains("frequency (hz)")
                    && (head.contains("z' (") || head.contains("-z'' ("))))
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_metrohm_nova_text(path)
    }
}

struct LandtReader;
impl DataReader for LandtReader {
    fn name(&self) -> &'static str {
        "landt"
    }
    fn can_read(&self, path: &Path, magic: &[u8]) -> bool {
        let ext = ext_lower(path);
        let head = String::from_utf8_lossy(magic).to_lowercase();
        matches!(ext.as_str(), "txt" | "csv")
            && (head.contains("testtime") && head.contains("capacity/mah"))
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        vendors::read_landt_file(path)
    }
}

struct GenericTextReader;
impl DataReader for GenericTextReader {
    fn name(&self) -> &'static str {
        "generic_text"
    }
    fn can_read(&self, path: &Path, _magic: &[u8]) -> bool {
        matches!(ext_lower(path).as_str(), "txt" | "csv" | "tsv" | "dat" | "asc")
    }
    fn read(&self, path: &Path) -> Result<ElectrochemDataset> {
        let mut ds = generic_text::read_delimited_text(path, None)?;
        biologic::infer_missing_params_from_signals(&mut ds);
        Ok(ds)
    }
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

pub fn default_readers() -> Vec<Box<dyn DataReader>> {
    vec![
        Box::new(BioLogicReader),
        Box::new(Hdf5Reader),
        Box::new(ParquetReader),
        Box::new(NetCdfReader),
        Box::new(GamryReader),
        Box::new(ZViewReader),
        Box::new(PalmSensReader),
        Box::new(AutolabReader),
        Box::new(IviumReader),
        Box::new(ZahnerReader),
        Box::new(NewareReader),
        Box::new(ArbinReader),
        Box::new(ChiReader),
        Box::new(MetrohmIntelloReader),
        Box::new(MetrohmDropSensReader),
        Box::new(MetrohmNovaTextReader),
        Box::new(LandtReader),
        Box::new(GenericTextReader),
    ]
}

/// Universal ingestion entry point: sniffs magic bytes and dispatches to the matching `DataReader`,
/// or applies an explicit `CustomImportProfile` when provided.
pub fn load_dataset(
    path: &Path,
    custom_profile: Option<&CustomImportProfile>,
) -> Result<ElectrochemDataset> {
    if !path.exists() {
        return Err(ElectrochemError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("File not found: {}", path.display()),
        )));
    }

    let mut file = File::open(path)?;
    let mut magic = [0u8; 2048];
    let n = file.read(&mut magic)?;
    let head = &magic[..n];

    if let Some(profile) = custom_profile {
        if head.starts_with(b"\x89HDF\r\n\x1a\n")
            || matches!(ext_lower(path).as_str(), "h5" | "hdf5")
        {
            return scientific::read_hdf5_file(path, Some(profile));
        }
        let mut ds = generic_text::read_delimited_text(path, Some(profile))?;
        biologic::infer_missing_params_from_signals(&mut ds);
        return Ok(ds);
    }

    for reader in default_readers() {
        if reader.can_read(path, head) {
            return reader.read(path);
        }
    }

    // Final fallback: attempt generic text parsing
    generic_text::read_delimited_text(path, None)
        .map(|mut ds| {
            biologic::infer_missing_params_from_signals(&mut ds);
            ds
        })
        .map_err(|_| ElectrochemError::UnsupportedFormat(path.display().to_string()))
}
