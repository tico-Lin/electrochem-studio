#!/usr/bin/env python3
"""Minimal ~50-line JSON-RPC 2.0 over stdio Sidecar Driver for ElectroChem Studio.
Adapt `connect` and `start_sequence` to wrap CHI, Gamry, PalmSens, Ivium, or PyVISA/PySerial hardware.
"""
import json
import math
import sys


def emit(payload: dict) -> None:
    sys.stdout.write(json.dumps(payload) + "\n")
    sys.stdout.flush()


def handle_start_sequence(req_id, params: dict) -> None:
    ch = int(params.get("channel_id", 1))
    steps = params.get("sequence", {}).get("steps", [])
    emit({"jsonrpc": "2.0", "id": req_id, "result": {"started": True, "channel_id": ch}})
    t = 0.0
    total = max(1, len(steps) * 20)
    idx = 0
    for step in steps:
        tech = step.get("technique", "CV")
        for k in range(20):
            idx += 1
            frac = k / 19.0
            if tech in ("PEIS", "GEIS"):
                f = 1e4 * (0.1 / 1e4) ** frac
                w = 2.0 * math.pi * f
                z = 12.0 + 180.0 / (1.0 + 1j * w * 180.0 * 2e-5)
                pt = {"channel_id": ch, "technique": tech, "time_s": t, "freq_hz": f, "z_re_ohm": z.real, "z_im_ohm": z.imag, "progress_pct": 100.0 * idx / total}
            else:
                e = float(step.get("e_start_v", 0.0)) + frac * 0.8
                i_a = 1.5e-3 * math.sin(math.pi * frac) + 2e-4
                pt = {"channel_id": ch, "technique": tech, "time_s": t, "e_we_v": e, "current_a": i_a, "progress_pct": 100.0 * idx / total}
            emit({"jsonrpc": "2.0", "method": "data_point", "params": pt})
            t += 0.1
    emit({"jsonrpc": "2.0", "method": "sequence_completed", "params": {"channel_id": ch}})


def main() -> None:
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        msg = json.loads(line)
        req_id, method, params = msg.get("id"), msg.get("method"), msg.get("params", {})
        if method == "initialize":
            emit({"jsonrpc": "2.0", "id": req_id, "result": {"driver_id": "sample-python-driver", "model": "OpenLab-PY100 (Sample Sidecar)", "vendor": "Community Python Driver", "serial_number": "PY-DEMO-01", "supports_sequence": True, "supports_pause": False, "channels": [{"channel_id": 1, "label": "Ch1 (Sample EIS)", "e_min_v": -5.0, "e_max_v": 5.0, "i_max_a": 1.0, "has_eis": True, "state": "Idle"}]}})
        elif method == "connect":
            emit({"jsonrpc": "2.0", "id": req_id, "result": {"connected": True, "address": params.get("address", "USB0")}})
        elif method == "start_sequence":
            handle_start_sequence(req_id, params)
        elif method in ("estop", "disconnect"):
            emit({"jsonrpc": "2.0", "id": req_id, "result": {"ok": True}})
            if method == "disconnect":
                break


if __name__ == "__main__":
    main()
