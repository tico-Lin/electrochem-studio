import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { backend, isTauriRuntime } from "../api/bridge";
import type {
  DatasetSummary,
  HalHubStatus,
  HalStreamUpdate,
  InstrumentSessionStatus,
  LiveStreamUpdate,
  WatchEvent,
  WatchFolderStatus,
} from "../types/electrochem";

export const INITIAL_WATCH_STATUS: WatchFolderStatus = {
  active: false,
  supported: true,
  folder_path: null,
  watched_files_count: 0,
  recent_events: [],
  channels: [],
};

export const INITIAL_SESSION_STATUS: InstrumentSessionStatus = {
  connected: false,
  running: false,
  mode: null,
  sdk_path: null,
  active_dataset_id: null,
  points_streamed: 0,
  progress_pct: 0,
  last_error: null,
};

export const INITIAL_HAL_STATUS: HalHubStatus = {
  connected: false,
  driver_kind: null,
  capabilities: null,
  any_running: false,
  estop_latched: false,
  estop_log: [],
  last_error: null,
};

interface UseInstrumentSessionCallbacks {
  onWatchSync: (allDatasets: DatasetSummary[], updatedDataset: DatasetSummary | null) => void;
  onStreamDataset: (dataset: DatasetSummary) => void;
}

/**
 * Isolated hook managing Scheme A Watch Folder polling status, legacy Autolab live stream,
 * and v1.5.0 Universal Open Instrument Hub (HAL) live streaming + Global E-STOP events.
 */
export function useInstrumentSession(callbacks: UseInstrumentSessionCallbacks) {
  const [watchStatus, setWatchStatus] = useState<WatchFolderStatus>(INITIAL_WATCH_STATUS);
  const [sessionStatus, setSessionStatus] =
    useState<InstrumentSessionStatus>(INITIAL_SESSION_STATUS);
  const [halStatus, setHalStatus] = useState<HalHubStatus>(INITIAL_HAL_STATUS);

  const { onWatchSync, onStreamDataset } = callbacks;

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlistenWatch: (() => void) | null = null;
    let unlistenStream: (() => void) | null = null;
    let unlistenHal: (() => void) | null = null;

    backend
      .watchFolderStatus()
      .then((st) => {
        if (!disposed) setWatchStatus(st);
      })
      .catch(() => {});
    backend
      .instrumentStatus()
      .then((st) => {
        if (!disposed) setSessionStatus(st);
      })
      .catch(() => {});
    backend
      .halStatus()
      .then((st) => {
        if (!disposed) setHalStatus(st);
      })
      .catch(() => {});

    listen<{ event: WatchEvent; dataset: DatasetSummary | null }>(
      "watch-folder-updated",
      (ev) => {
        if (disposed) return;
        const { dataset } = ev.payload;
        backend
          .watchFolderStatus()
          .then((st) => {
            if (!disposed) setWatchStatus(st);
          })
          .catch(() => {});
        backend
          .listDatasets()
          .then((all) => {
            if (!disposed) onWatchSync(all, dataset);
          })
          .catch(() => {});
      }
    )
      .then((fn) => {
        if (disposed) fn();
        else unlistenWatch = fn;
      })
      .catch(() => {});

    listen<LiveStreamUpdate>("instrument-stream-update", (ev) => {
      if (disposed) return;
      const { status, dataset } = ev.payload;
      setSessionStatus(status);
      if (dataset) {
        onStreamDataset(dataset);
      }
    })
      .then((fn) => {
        if (disposed) fn();
        else unlistenStream = fn;
      })
      .catch(() => {});

    listen<HalStreamUpdate>("hal-stream-update", (ev) => {
      if (disposed) return;
      const { status, dataset } = ev.payload;
      setHalStatus(status);
      if (dataset) {
        onStreamDataset(dataset);
      }
    })
      .then((fn) => {
        if (disposed) fn();
        else unlistenHal = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlistenWatch?.();
      unlistenStream?.();
      unlistenHal?.();
    };
  }, [onWatchSync, onStreamDataset]);

  const triggerGlobalEstop = useCallback(async (reason = "User E-STOP from TopRibbon") => {
    if (!isTauriRuntime()) {
      setHalStatus((prev) => ({
        ...prev,
        any_running: false,
        estop_latched: true,
        estop_log: [
          {
            timestamp_iso8601: new Date().toISOString(),
            driver_id: prev.capabilities?.driver_id ?? "none",
            stopped_channels: [],
            reason,
          },
          ...prev.estop_log,
        ],
      }));
      return;
    }
    try {
      const updated = await backend.halEstop(reason);
      setHalStatus(updated);
    } catch {
      // Fallback: still attempt stopping legacy Autolab measurement if active
    }
    if (sessionStatus.running) {
      backend
        .instrumentStopMeasurement()
        .then((st) => setSessionStatus(st))
        .catch(() => {});
    }
  }, [sessionStatus.running]);

  return {
    watchStatus,
    setWatchStatus,
    sessionStatus,
    setSessionStatus,
    halStatus,
    setHalStatus,
    triggerGlobalEstop,
    halConnected: halStatus.connected || sessionStatus.connected,
    halAnyRunning: halStatus.any_running || sessionStatus.running,
    estopLatched: halStatus.estop_latched,
    liveInstrumentActive:
      watchStatus.active || sessionStatus.running || halStatus.any_running,
  };
}
