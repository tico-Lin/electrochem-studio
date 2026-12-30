import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { backend, isTauriRuntime, pickInstallerSaveNative } from "../api/bridge";
import type {
  UpdateCheckResult,
  UpdaterProgressEvent,
  UpdaterSettings,
} from "../types/electrochem";

export function useAutoUpdater() {
  const [settings, setSettings] = useState<UpdaterSettings>({
    has_token: false,
    auto_check_on_startup: true,
    repo: "tico-Lin/electrochem-studio",
    current_version: "1.8.0",
  });
  const [checkResult, setCheckResult] = useState<UpdateCheckResult | null>(null);
  const [checking, setChecking] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [progress, setProgress] = useState<UpdaterProgressEvent | null>(null);
  const [savedPath, setSavedPath] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const checkNow = useCallback(async () => {
    if (!isTauriRuntime()) return null;
    setChecking(true);
    setError(null);
    try {
      const res = await backend.updaterCheck();
      setCheckResult(res);
      if (res.error && !res.latest_version) {
        setError(res.error);
      }
      return res;
    } catch (err) {
      setError(String(err));
      return null;
    } finally {
      setChecking(false);
    }
  }, []);

  const saveSettings = useCallback(
    async (token: string | null, clearToken: boolean, autoCheckOnStartup: boolean) => {
      if (!isTauriRuntime()) return;
      setError(null);
      try {
        const next = await backend.updaterSaveSettings(token, clearToken, autoCheckOnStartup);
        setSettings(next);
      } catch (err) {
        setError(String(err));
      }
    },
    []
  );

  const downloadInstaller = useCallback(async () => {
    if (!isTauriRuntime() || !checkResult?.asset_download_url) return null;
    setError(null);
    setSavedPath(null);
    try {
      const target = await pickInstallerSaveNative(
        checkResult.asset_name ?? `ElectroChem.Studio_${checkResult.latest_version ?? "latest"}_x64-setup.exe`
      );
      if (!target) return null;
      setDownloading(true);
      setProgress({ stage: "downloading", downloaded_bytes: 0, total_bytes: null, percent: 0 });
      const outPath = await backend.updaterDownloadInstaller(
        checkResult.asset_download_url,
        checkResult.asset_api_url,
        checkResult.asset_sha256,
        target
      );
      setSavedPath(outPath);
      return outPath;
    } catch (err) {
      setError(String(err));
      return null;
    } finally {
      setDownloading(false);
    }
  }, [checkResult]);

  const installInPlace = useCallback(async () => {
    if (!isTauriRuntime() || !checkResult?.manifest_url) return false;
    setDownloading(true);
    setError(null);
    try {
      return await backend.updaterInstallInPlace(checkResult.manifest_url);
    } catch (err) {
      setError(String(err));
      return false;
    } finally {
      setDownloading(false);
    }
  }, [checkResult]);

  const applySeamlessUpdate = useCallback(async () => {
    if (!isTauriRuntime() || !checkResult) return false;
    if (checkResult.has_in_place_signature && checkResult.manifest_url) {
      return installInPlace();
    }
    if (!checkResult.asset_download_url) return false;
    setDownloading(true);
    setError(null);
    setSavedPath(null);
    setProgress({ stage: "downloading", downloaded_bytes: 0, total_bytes: null, percent: 0 });
    try {
      return await backend.updaterDownloadAndApplySilent({
        url: checkResult.asset_download_url,
        apiAssetUrl: checkResult.asset_api_url,
        expectedSha256: checkResult.asset_sha256,
        sha256sumsUrl: checkResult.sha256sums_url ?? null,
        assetName: checkResult.asset_name,
      });
    } catch (err) {
      setError(String(err));
      return false;
    } finally {
      setDownloading(false);
    }
  }, [checkResult, installInPlace]);

  const openReleasePage = useCallback(async () => {
    const url = checkResult?.release_url ?? "https://github.com/tico-Lin/electrochem-studio/releases";
    if (!isTauriRuntime()) {
      window.open(url, "_blank", "noopener,noreferrer");
      return;
    }
    try {
      await backend.updaterOpenUrl(url);
    } catch (err) {
      setError(String(err));
    }
  }, [checkResult]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    let timer: number | null = null;
    backend
      .updaterGetSettings()
      .then((s) => {
        if (!active) return;
        setSettings(s);
        if (s.auto_check_on_startup) {
          timer = window.setTimeout(() => {
            if (active) void checkNow();
          }, 2500);
        }
      })
      .catch(() => {});

    let unlisten: (() => void) | null = null;
    listen<UpdaterProgressEvent>("updater-progress", (evt) => {
      if (active) setProgress(evt.payload);
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    return () => {
      active = false;
      if (timer !== null) window.clearTimeout(timer);
      unlisten?.();
    };
  }, [checkNow]);

  return {
    settings,
    checkResult,
    checking,
    downloading,
    progress,
    savedPath,
    error,
    checkNow,
    saveSettings,
    downloadInstaller,
    installInPlace,
    applySeamlessUpdate,
    openReleasePage,
  };
}
