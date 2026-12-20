# ElectroChem Studio

Commercial-grade, ultra-lightweight, universal electrochemistry desktop (**Windows**) & mobile (**iOS**) application built with **Tauri v2** (Rust core + React/TypeScript/Tailwind/uPlot frontend) from a single codebase and single entry point.

## Single-Entry-Point Commands

### 1. Development & Desktop Launch (Windows / Linux / macOS)
```bash
npm install
npm run tauri:dev
```

### 2. Production Build — Windows Native Installer (`.exe` / `.msi`, zero Python runtime)
```bash
npm run tauri:build
```

### 3. Production Build — iOS Native App (`aarch64-apple-ios`, 100% offline with Files/`UIDocumentPicker`)
```bash
# On macOS with Xcode & `rustup target add aarch64-apple-ios`
npm run tauri:ios:init
npm run tauri:ios:build
```

### 4. Unified Headless CLI (same binary)
```bash
# Launch GUI (default)
electrochem-studio [gui]

# Convert any supported format (e.g. .mpr -> FAIR flat .h5 / Origin 3-row .tsv / .parquet)
electrochem-studio convert sample_C01.mpr out.h5 --format h5
electrochem-studio convert sample_C01.mpr origin.tsv --format origin-tsv

# Deterministic analysis (cv | gcd | eis | lsv | gitt | transient)
electrochem-studio analyze sample_peis.mpr --module eis --circuit "R0-p(Q1,R1-W1)" --output eis.json
electrochem-studio analyze sample_gcd.mpr --module gcd --mass-mg 2.0 --area-cm2 1.0

# Parallel multi-core batch conversion
electrochem-studio batch ./raw_data ./fair_archive --format h5
```

## Verification Suite
```bash
# Static & Frontend checks + i18n/Theme tests
npm run typecheck && npm run build && npm test

# Rust clippy (-D warnings), physics unit tests, export round-trip & 10M-row benchmark
cd src-tauri
cargo clippy --all-targets -- -D warnings
cargo test
cargo test --release --test benchmark_10m -- --nocapture
```
