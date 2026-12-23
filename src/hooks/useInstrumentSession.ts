import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { backend, isTauriRuntime } from "../api/bridge";
import type {
  DatasetSummary,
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

interface UseInstrumentSessionCallbacks {
  onWatchSync: (allDatasets: DatasetSummary[], updatedDataset: DatasetSummary | null) => void;
  onStreamDataset: (dataset: DatasetSummary) => void;
}

/**
 * Isolated hook managing Watch Folder polling status and Metrohm Autolab SDK / Mock Simulator
 * live streaming Tauri events, decoupled from workspace rendering state.
 */
export function useInstrumentSession(callbacks: UseInstrumentSessionCallbacks) {
  const [watchStatus, setWatchStatus] = useState<WatchFolderStatus>(INITIAL_WATCH_STATUS);
  const [sessionStatus, setSessionStatus] =
    useState<InstrumentSessionStatus>(INITIAL_SESSION_STATUS);

  const { onWatchSync, onStreamDataset } = callbacks;

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlistenWatch: (() => void) | null = null;
    let unlistenStream: (() => void) | null = null;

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

    return () => {
      disposed = true;
      unlistenWatch?.();
      unlistenStream?.();
    };
  }, [onWatchSync, onStreamDataset]);

  return {
    watchStatus,
    setWatchStatus,
    sessionStatus,
    setSessionStatus,
    liveInstrumentActive: watchStatus.active || sessionStatus.running,
  };
}
