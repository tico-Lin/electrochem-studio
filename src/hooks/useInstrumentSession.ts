import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { backend, isTauriRuntime } from "../api/bridge";
import type {
  DatasetSummary,
  HalHubStatus,
  HalStreamUpdate,
  InstrumentSessionStatus,
  LiveNowPlayingState,
  LiveStreamUpdate,
  WatchEvent,
  WatchFolderStatus,
} from "../types/electrochem";

export const STREAM_THROTTLE_MS = 250;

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
  onWatchSync: (
    allDatasets: DatasetSummary[],
    updatedDataset: DatasetSummary | null,
    autoFollow: boolean
  ) => void;
  onStreamDataset: (dataset: DatasetSummary, autoFollow: boolean) => void;
}

/**
 * Isolated hook managing:
 * - Scheme A Watch Folder polling status + immediate recent-file pickup
 * - Scheme B Universal Open Instrument Hub (HAL) & Autolab live streaming
 * - 250 ms trailing throttle to guarantee smooth >= 60 FPS rendering under high-rate streaming
 * - Auto-Follow Live toggle & derived "Live Now Playing" banner state
 */
export function useInstrumentSession(callbacks: UseInstrumentSessionCallbacks) {
  const [watchStatus, setWatchStatus] = useState<WatchFolderStatus>(INITIAL_WATCH_STATUS);
  const [sessionStatus, setSessionStatus] =
    useState<InstrumentSessionStatus>(INITIAL_SESSION_STATUS);
  const [halStatus, setHalStatus] = useState<HalHubStatus>(INITIAL_HAL_STATUS);
  const [autoFollowLive, setAutoFollowLive] = useState<boolean>(true);
  const [liveStartedAtMs, setLiveStartedAtMs] = useState<number>(() => Date.now());
  const [lastLiveDataset, setLastLiveDataset] = useState<DatasetSummary | null>(null);
  const [lastStreamTickMs, setLastStreamTickMs] = useState<number>(() => Date.now());

  const { onWatchSync, onStreamDataset } = callbacks;

  const autoFollowRef = useRef(autoFollowLive);
  useEffect(() => {
    autoFollowRef.current = autoFollowLive;
  }, [autoFollowLive]);

  // 250ms trailing throttle for rapid instrument stream updates
  const lastFlushRef = useRef<number>(0);
  const pendingDsRef = useRef<DatasetSummary | null>(null);
  const throttleTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const emitThrottledDataset = useCallback(
    (ds: DatasetSummary, forceImmediate = false) => {
      const flush = (target: DatasetSummary) => {
        lastFlushRef.current = Date.now();
        pendingDsRef.current = null;
        setLastLiveDataset(target);
        setLastStreamTickMs(Date.now());
        onStreamDataset(target, autoFollowRef.current);
      };

      const elapsed = Date.now() - lastFlushRef.current;
      if (forceImmediate || elapsed >= STREAM_THROTTLE_MS) {
        if (throttleTimerRef.current) {
          clearTimeout(throttleTimerRef.current);
          throttleTimerRef.current = null;
        }
        flush(ds);
        return;
      }

      pendingDsRef.current = ds;
      if (!throttleTimerRef.current) {
        throttleTimerRef.current = setTimeout(() => {
          throttleTimerRef.current = null;
          if (pendingDsRef.current) {
            flush(pendingDsRef.current);
          }
        }, STREAM_THROTTLE_MS - elapsed);
      }
    },
    [onStreamDataset]
  );

  // Record session start time whenever live acquisition or watching starts
  const liveActive = watchStatus.active || sessionStatus.running || halStatus.any_running;
  const prevLiveActiveRef = useRef(false);
  useEffect(() => {
    if (liveActive && !prevLiveActiveRef.current) {
      setLiveStartedAtMs(Date.now());
      setAutoFollowLive(true);
    }
    prevLiveActiveRef.current = liveActive;
  }, [liveActive]);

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
        if (dataset) {
          setLastLiveDataset(dataset);
          setLastStreamTickMs(Date.now());
        }
        backend
          .watchFolderStatus()
          .then((st) => {
            if (!disposed) setWatchStatus(st);
          })
          .catch(() => {});
        backend
          .listDatasets()
          .then((all) => {
            if (!disposed) onWatchSync(all, dataset, autoFollowRef.current);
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
        emitThrottledDataset(dataset, !status.running);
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
        emitThrottledDataset(dataset, !status.any_running);
      }
    })
      .then((fn) => {
        if (disposed) fn();
        else unlistenHal = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      if (throttleTimerRef.current) {
        clearTimeout(throttleTimerRef.current);
        throttleTimerRef.current = null;
      }
      unlistenWatch?.();
      unlistenStream?.();
      unlistenHal?.();
    };
  }, [onWatchSync, emitThrottledDataset]);

  const triggerGlobalEstop = useCallback(
    async (reason = "User E-STOP from TopRibbon") => {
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
        // Fallback: still stop legacy Autolab measurement if active
      }
      if (sessionStatus.running) {
        backend
          .instrumentStopMeasurement()
          .then((st) => setSessionStatus(st))
          .catch(() => {});
      }
    },
    [sessionStatus.running]
  );

  // Derive unified "Live Now Playing" status bar payload whenever Direct Control OR Watch Folder is active
  const liveNowPlaying: LiveNowPlayingState | null = useMemo(() => {
    // Priority 1: Active HAL running channel
    const runningHalCh = halStatus.capabilities?.channels.find(
      (c) => c.state === "Running" || c.state === "Armed"
    );
    if (halStatus.connected && runningHalCh) {
      const dsMatch =
        lastLiveDataset && lastLiveDataset.id === runningHalCh.active_dataset_id
          ? lastLiveDataset
          : lastLiveDataset;
      return {
        source: "hal",
        driverName: halStatus.capabilities?.model ?? String(halStatus.driver_kind ?? "HAL"),
        channelLabel: runningHalCh.label,
        datasetId: runningHalCh.active_dataset_id ?? dsMatch?.id ?? null,
        datasetName: dsMatch?.name ?? `${runningHalCh.label} Live`,
        technique: dsMatch?.metadata.technique ?? "LIVE",
        running: true,
        startedAtMs: liveStartedAtMs,
        lastUpdatedMs: lastStreamTickMs,
        currentEWeV: null,
        currentIA: dsMatch?.metadata.applied_current_a ?? null,
        pointCount: runningHalCh.points_streamed ?? dsMatch?.row_count ?? 0,
        cycleCount: dsMatch?.cycles.length ?? 0,
      };
    }

    // Priority 2: Legacy Autolab SDK / Mock Simulator running
    if (sessionStatus.running) {
      return {
        source: "autolab",
        driverName:
          sessionStatus.mode === "AutolabSdk"
            ? "Metrohm Autolab SDK"
            : "Autolab Live Simulator",
        channelLabel: "Ch1",
        datasetId: sessionStatus.active_dataset_id ?? lastLiveDataset?.id ?? null,
        datasetName: lastLiveDataset?.name ?? "Autolab Live",
        technique: lastLiveDataset?.metadata.technique ?? "CV",
        running: true,
        startedAtMs: liveStartedAtMs,
        lastUpdatedMs: lastStreamTickMs,
        currentEWeV: null,
        currentIA: lastLiveDataset?.metadata.applied_current_a ?? null,
        pointCount: sessionStatus.points_streamed,
        cycleCount: lastLiveDataset?.cycles.length ?? 0,
      };
    }

    // Priority 3: Scheme A Watch Folder active (shows newest live channel OR monitoring state)
    if (watchStatus.active) {
      const channels = watchStatus.channels ?? [];
      const newestCh =
        channels.length > 0
          ? [...channels].sort((a, b) => b.last_updated_epoch_ms - a.last_updated_epoch_ms)[0]
          : null;
      if (newestCh) {
        return {
          source: "watch",
          driverName: "Live View (Watch Folder)",
          channelLabel: newestCh.channel_label,
          datasetId: newestCh.dataset_id,
          datasetName: newestCh.dataset_name,
          technique: newestCh.technique,
          running: true,
          startedAtMs: liveStartedAtMs,
          lastUpdatedMs: newestCh.last_updated_epoch_ms || lastStreamTickMs,
          currentEWeV: newestCh.current_e_we_v,
          currentIA: newestCh.current_i_a,
          pointCount: newestCh.point_count,
          cycleCount: newestCh.cycle_count,
        };
      }
      return {
        source: "watch",
        driverName: "Live View (Watch Folder)",
        channelLabel: "—",
        datasetId: null,
        datasetName: watchStatus.folder_path ?? "",
        technique: "WATCH",
        running: false,
        startedAtMs: liveStartedAtMs,
        lastUpdatedMs: lastStreamTickMs,
        currentEWeV: null,
        currentIA: null,
        pointCount: 0,
        cycleCount: 0,
      };
    }

    return null;
  }, [
    halStatus,
    sessionStatus,
    watchStatus,
    lastLiveDataset,
    liveStartedAtMs,
    lastStreamTickMs,
  ]);

  return {
    watchStatus,
    setWatchStatus,
    sessionStatus,
    setSessionStatus,
    halStatus,
    setHalStatus,
    autoFollowLive,
    setAutoFollowLive,
    liveNowPlaying,
    triggerGlobalEstop,
    halConnected: halStatus.connected || sessionStatus.connected,
    halAnyRunning: halStatus.any_running || sessionStatus.running,
    estopLatched: halStatus.estop_latched,
    liveInstrumentActive: liveActive,
  };
}
