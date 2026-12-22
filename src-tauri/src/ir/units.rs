use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CurrentUnit {
    A,
    #[default]
    #[serde(rename = "mA")]
    MilliA,
    #[serde(rename = "uA")]
    MicroA,
    #[serde(rename = "nA")]
    NanoA,
    #[serde(rename = "mA/cm2")]
    MilliAPerCm2,
    #[serde(rename = "A/g")]
    APerG,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PotentialUnit {
    #[default]
    V,
    #[serde(rename = "mV")]
    MilliV,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScanRateUnit {
    #[serde(rename = "V/s")]
    VPerS,
    #[default]
    #[serde(rename = "mV/s")]
    MilliVPerS,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CapacityUnit {
    #[default]
    #[serde(rename = "mAh/g")]
    MilliAhPerG,
    #[serde(rename = "mAh/cm2")]
    MilliAhPerCm2,
    #[serde(rename = "mAh")]
    MilliAh,
    #[serde(rename = "C/g")]
    CPerG,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CapacitanceUnit {
    #[default]
    #[serde(rename = "F/g")]
    FPerG,
    #[serde(rename = "F/cm2")]
    FPerCm2,
    #[serde(rename = "mF/cm2")]
    MilliFPerCm2,
    F,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TimeUnit {
    #[default]
    #[serde(rename = "s")]
    Seconds,
    #[serde(rename = "min")]
    Minutes,
    #[serde(rename = "h")]
    Hours,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DisplayUnitPrefs {
    pub current_unit: CurrentUnit,
    pub potential_unit: PotentialUnit,
    pub scan_rate_unit: ScanRateUnit,
    pub capacity_unit: CapacityUnit,
    pub capacitance_unit: CapacitanceUnit,
    pub time_unit: TimeUnit,
}

impl CurrentUnit {
    pub fn from_si(self, amps: f64, mass_g: Option<f64>, area_cm2: Option<f64>) -> f64 {
        match self {
            Self::A => amps,
            Self::MilliA => amps * 1e3,
            Self::MicroA => amps * 1e6,
            Self::NanoA => amps * 1e9,
            Self::MilliAPerCm2 => (amps * 1e3) / area_cm2.unwrap_or(1.0).max(1e-12),
            Self::APerG => amps / mass_g.unwrap_or(1.0).max(1e-12),
        }
    }

    pub fn to_si(self, val: f64, mass_g: Option<f64>, area_cm2: Option<f64>) -> f64 {
        match self {
            Self::A => val,
            Self::MilliA => val * 1e-3,
            Self::MicroA => val * 1e-6,
            Self::NanoA => val * 1e-9,
            Self::MilliAPerCm2 => val * 1e-3 * area_cm2.unwrap_or(1.0),
            Self::APerG => val * mass_g.unwrap_or(1.0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::MilliA => "mA",
            Self::MicroA => "µA",
            Self::NanoA => "nA",
            Self::MilliAPerCm2 => "mA cm⁻²",
            Self::APerG => "A g⁻¹",
        }
    }
}

impl PotentialUnit {
    pub fn from_si(self, volts: f64) -> f64 {
        match self {
            Self::V => volts,
            Self::MilliV => volts * 1e3,
        }
    }

    pub fn to_si(self, val: f64) -> f64 {
        match self {
            Self::V => val,
            Self::MilliV => val * 1e-3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::V => "V",
            Self::MilliV => "mV",
        }
    }
}

impl ScanRateUnit {
    pub fn from_si(self, v_per_s: f64) -> f64 {
        match self {
            Self::VPerS => v_per_s,
            Self::MilliVPerS => v_per_s * 1e3,
        }
    }

    pub fn to_si(self, val: f64) -> f64 {
        match self {
            Self::VPerS => val,
            Self::MilliVPerS => val * 1e-3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::VPerS => "V s⁻¹",
            Self::MilliVPerS => "mV s⁻¹",
        }
    }
}

impl TimeUnit {
    pub fn from_si(self, seconds: f64) -> f64 {
        match self {
            Self::Seconds => seconds,
            Self::Minutes => seconds / 60.0,
            Self::Hours => seconds / 3600.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Seconds => "s",
            Self::Minutes => "min",
            Self::Hours => "h",
        }
    }
}

/// Detect SI multiplier for a current column header string.
pub fn current_scale_to_amps(header: &str) -> f64 {
    let h = header.to_lowercase();
    if h.contains("/na") || h.contains("(na)") || h.contains("[na]") {
        1e-9
    } else if h.contains("/ua")
        || h.contains("/µa")
        || h.contains("/μa")
        || h.contains("(ua)")
        || h.contains("(µa)")
        || h.contains("(μa)")
        || h.contains("[ua]")
        || h.contains("[µa]")
        || h.contains("[μa]")
    {
        1e-6
    } else if h.contains("/ma") || h.contains("(ma)") || h.contains("[ma]") || h.ends_with("ma") {
        1e-3
    } else {
        1.0
    }
}

/// Detect SI multiplier for a potential column header string.
pub fn potential_scale_to_volts(header: &str) -> f64 {
    let h = header.to_lowercase();
    if h.contains("/mv") || h.contains("(mv)") || h.contains("[mv]") {
        1e-3
    } else {
        1.0
    }
}

/// Detect SI multiplier for a charge column header string to Coulombs (C).
pub fn charge_scale_to_coulombs(header: &str) -> f64 {
    let h = header.to_lowercase();
    if h.contains("ma.h") || h.contains("mah") {
        3.6 // 1 mAh = 0.001 A * 3600 s = 3.6 C
    } else if h.contains("a.h") || h.contains("/ah") || h.contains("(ah)") {
        3600.0
    } else if h.contains("mc") {
        1e-3
    } else if h.contains("uc") || h.contains("µc") {
        1e-6
    } else {
        1.0
    }
}

/// Detect SI multiplier for a time column header string to seconds (s).
pub fn time_scale_to_seconds(header: &str) -> f64 {
    let h = header.to_lowercase();
    if h.contains("/ms") || h.contains("(ms)") || h.contains("[ms]") {
        1e-3
    } else if h.contains("/min") || h.contains("(min)") || h.contains("[min]") {
        60.0
    } else if h.contains("/h") || h.contains("(h)") || h.contains("hour") {
        3600.0
    } else {
        1.0
    }
}
