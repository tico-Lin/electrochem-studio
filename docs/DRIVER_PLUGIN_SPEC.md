# ElectroChem Studio — Open Driver Plugin Specification (v1.0)

> **Zero Proprietary DLL Policy**: ElectroChem Studio is 100% open-source (MIT) and **never** bundles proprietary vendor SDKs, DLLs, firmware blobs, or commercial instrument libraries (`EClib64.dll`, `EcoChemie.Autolab.Sdk.dll`, CHI/Gamry/PalmSens/Ivium SDKs, etc.).
>
> Instead, instruments connect locally on the user's PC via:
> 1. **Scheme A — Live View**: Incremental zero-copy Watch Folder (`memmap2` `.mpr` tail reader + line-offset `.mpt`/`.csv`/`.txt` reader) that works with every vendor out of the box with zero license friction.
> 2. **Scheme B — Direct Control**: Either the user's own locally installed vendor software/SDK (BYO-DLL / COM automation) or an external **JSON-RPC 2.0 over stdio Sidecar Driver** written in Python, C#, Rust, Go, or Node.js.

---

## 1. Driver Discovery (`*.driver.json`)

At runtime, ElectroChem Studio scans the following folders for `*.driver.json` manifest files:
- `./drivers/`
- `./examples/drivers/`
- `<executable_dir>/drivers/`
- Any custom plugin directory specified by the user.

### Manifest Schema
```json
{
  "id": "community-chi-serial",
  "name": "CHI 660E / 760E Community Driver",
  "vendor": "CH Instruments (Community)",
  "version": "1.0.0",
  "protocol_version": "1.0",
  "executable": "python3",
  "args": ["sample_python_driver.py"],
  "description": "Connects local CHI/Gamry/PalmSens/Ivium potentiostats over JSON-RPC stdio"
}
```

> **Windows Tip**: If `python3` is not on your Windows `PATH`, set `"executable": "python"` or `"py"`. Paths in `args` are resolved relative to the manifest's directory.

---

## 2. Transport & Framing

- **Transport**: Newline-delimited **JSON-RPC 2.0** messages (`\n`) over standard input (`stdin`) and standard output (`stdout`).
- **Rule**: Sidecars **must** flush `stdout` after every JSON line and **must not** print human logs to `stdout` (write diagnostic logs to `stderr` instead).
- **Units**: All physical values exchanged over JSON-RPC strictly use **SI base units** (`time_s`, `e_we_v`, `current_a`, `freq_hz`, `z_re_ohm`, `z_im_ohm`), except `amplitude_mv` on `PEIS` steps.

---

## 3. Host → Sidecar Requests

### 3.1 `initialize`
Handshake executed immediately after spawning the sidecar. Return the instrument's `DeviceCapabilities` so ElectroChem Studio can enforce hardware `SafetyInterlock` checks before starting any experiment.

Request:
```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"client":"ElectroChem Studio","protocol_version":"1.0"}}
```

Response:
```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "driver_id": "sample-python-driver",
    "model": "OpenLab-100 (Python Sidecar)",
    "vendor": "Community Open Hardware",
    "serial_number": "PY-SIM-001",
    "supports_sequence": true,
    "supports_pause": false,
    "channels": [
      {
        "channel_id": 1,
        "label": "Ch1 (Full EIS)",
        "e_min_v": -5.0,
        "e_max_v": 5.0,
        "i_max_a": 1.0,
        "has_eis": true,
        "state": "Idle"
      }
    ]
  }
}
```

### 3.2 `connect`
Opens the local USB / Serial / Ethernet instrument link.

Request:
```json
{"jsonrpc":"2.0","id":2,"method":"connect","params":{"address":"USB0"}}
```
Response:
```json
{"jsonrpc":"2.0","id":2,"result":{"connected":true}}
```

### 3.3 `start_sequence`
Starts an `ExperimentSequence` on `channel_id`. The host has already run `SafetyInterlock::enforce` against the reported `ChannelCapabilities`.

Request:
```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "method": "start_sequence",
  "params": {
    "channel_id": 1,
    "sequence": {
      "schema_version": "1.5.0",
      "name": "CV + PEIS",
      "steps": [
        {"technique": "OCV", "duration_s": 5.0, "sample_interval_s": 0.5},
        {"technique": "CV", "e_start_v": 0.0, "e_vertex1_v": 1.0, "e_vertex2_v": 0.0, "e_end_v": 0.0, "scan_rate_v_s": 0.05, "cycles": 2}
      ]
    }
  }
}
```

While running, the sidecar streams JSON-RPC **notifications** (no `"id"` field) on `stdout`:

- **`data_point` notification**:
```json
{"jsonrpc":"2.0","method":"data_point","params":{"channel_id":1,"technique":"CV","time_s":0.5,"e_we_v":0.25,"current_a":0.0012,"progress_pct":25.0}}
```
  For EIS (`PEIS`/`GEIS`), populate `freq_hz`, `z_re_ohm`, and `z_im_ohm` (standard sign convention: capacitive `z_im_ohm < 0`).

- **`sequence_completed` notification**:
```json
{"jsonrpc":"2.0","method":"sequence_completed","params":{"channel_id":1}}
```

- **`error` notification** (if a hardware fault occurs mid-run):
```json
{"jsonrpc":"2.0","method":"error","params":{"channel_id":1,"message":"Compliance voltage reached"}}
```

### 3.4 `estop` & `disconnect`
- **`estop`**: Immediately open the cell relay / turn off cell output on all channels and abort any running sequence.
- **`disconnect`**: Cleanly release the USB/COM/Ethernet handle and exit with code `0`.

---

## 4. Safety & Community Guidelines

1. **Always honor `estop`**: Hardware drivers must immediately switch the cell OFF when receiving `estop` or when `stdin` reaches EOF (fail-safe if the UI exits unexpectedly).
2. **Accurate Capability Bounds**: Report conservative `e_min_v`, `e_max_v`, `i_max_a`, and `has_eis` in `initialize` so `SafetyInterlock` protects the user's cell.
3. **Reference Implementation**: See [`examples/drivers/sample_python_driver.py`](../examples/drivers/sample_python_driver.py) (~50 lines, standard library only) for a runnable starting template you can adapt for CHI, Gamry, PalmSens, Ivium, or custom open hardware (e.g., Rodeostat / Stat-i-400).

---

## 5. Community Localization (Extensible i18n)

ElectroChem Studio ships with 4 complete built-in locales (`en-US`, `zh-TW`, `zh-CN`, `ja-JP`) and supports runtime registration of additional languages (`ko-KR`, `de-DE`, `fr-FR`, `es-ES`, etc.) via `registerCommunityLocale()` in `src/i18n/index.tsx`. Missing or empty keys automatically fall back to `en-US`, so partial community PRs never break the UI.
