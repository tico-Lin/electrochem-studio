import { useSyncExternalStore } from "react";
import type { ChannelTelemetrySnapshot } from "../types/electrochem";

/**
 * Isolated external telemetry store backed by `useSyncExternalStore`.
 * Receiving 1 Hz `instrument://telemetry` ticks here NEVER re-renders `App.tsx`,
 * `PlotDeck`, `AnalysisWorkbench`, `ProjectExplorer`, or `InspectorPanel` —
 * only components explicitly subscribed inside `LiveWorkbench` re-render.
 */
type Listener = () => void;

const listeners = new Set<Listener>();
let snapshot: Record<number, ChannelTelemetrySnapshot> = {};

function emit() {
  for (const fn of listeners) {
    fn();
  }
}

function subscribe(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function getAllSnapshot(): Record<number, ChannelTelemetrySnapshot> {
  return snapshot;
}

/**
 * Ingest either a single `ChannelTelemetrySnapshot` or a `Vec<ChannelTelemetrySnapshot>` batch
 * emitted by the Rust backend on `"instrument://telemetry"`.
 */
export function pushTelemetryBatch(
  payload: ChannelTelemetrySnapshot | ChannelTelemetrySnapshot[]
): void {
  const list = Array.isArray(payload) ? payload : [payload];
  if (list.length === 0) return;
  let next: Record<number, ChannelTelemetrySnapshot> | null = null;
  for (const snap of list) {
    if (!snap || typeof snap.channel_id !== "number") continue;
    if (next === null) next = { ...snapshot };
    next[snap.channel_id] = snap;
  }
  if (next !== null) {
    snapshot = next;
    emit();
  }
}

export function clearLiveTelemetry(): void {
  if (Object.keys(snapshot).length === 0) return;
  snapshot = {};
  emit();
}

export function getTelemetryStoreSnapshot(): Record<number, ChannelTelemetrySnapshot> {
  return snapshot;
}

export function useAllLiveTelemetry(): Record<number, ChannelTelemetrySnapshot> {
  return useSyncExternalStore(subscribe, getAllSnapshot, getAllSnapshot);
}

export function useChannelTelemetry(
  channelId: number | null | undefined
): ChannelTelemetrySnapshot | null {
  return useSyncExternalStore(
    subscribe,
    () => (channelId == null ? null : snapshot[channelId] ?? null),
    () => null
  );
}
