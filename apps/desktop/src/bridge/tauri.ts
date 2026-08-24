import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';

import type {
  AddPreview,
  ActivationPreview,
  AddPreviewInput,
  AppSettings,
  AppSnapshot,
  DesktopEvent,
  DownloadedUpdateResult,
  EngineEvent,
  ExternalAction,
  PreviewFilePage,
  ProxyCredentialResult,
  QueueMove,
  RemoveTorrentInput,
  TorrentFilePage,
  TorrentSummary,
  UpdateCheckResult
} from './dto';
import type { BitQuarryBridge } from './types';

export const ENGINE_EVENT_NAME = 'bitquarry://engine-event';
export const DESKTOP_EVENT_NAME = 'bitquarry://desktop-event';

function onePath(value: string | string[] | null): string | null {
  return Array.isArray(value) ? (value[0] ?? null) : value;
}
export function runningInTauri(): boolean {
  return isTauri();
}

export function createTauriBridge(): BitQuarryBridge {
  return {
    runtime: 'tauri',
    getSnapshot: () => invoke<AppSnapshot>('get_app_snapshot'),
    async subscribe(listener) {
      return listen<EngineEvent>(ENGINE_EVENT_NAME, (event) => listener(event.payload));
    },
    async subscribeDesktop(listener) {
      return listen<DesktopEvent>(DESKTOP_EVENT_NAME, (event) => listener(event.payload));
    },
    desktopReady: () => invoke<number>('desktop_ready'),
    takeActivationPreview: () => invoke<ActivationPreview>('take_activation_preview'),
    openExternalAction: (action: ExternalAction) =>
      invoke<void>('open_external_action', { action }),
    checkForUpdates: () => invoke<UpdateCheckResult>('check_for_updates'),
    downloadUpdate: (version: string) =>
      invoke<DownloadedUpdateResult>('download_update', { version }),
    applyUpdate: (version: string) => invoke<void>('apply_update', { version }),
    async chooseTorrentFile() {
      return onePath(
        await open({
          title: 'Add a torrent',
          multiple: false,
          directory: false,
          filters: [{ name: 'BitTorrent metadata', extensions: ['torrent'] }]
        })
      );
    },
    async chooseDownloadFolder(defaultPath) {
      return onePath(
        await open({
          title: 'Choose a download folder',
          multiple: false,
          directory: true,
          ...(defaultPath ? { defaultPath } : {})
        })
      );
    },
    inspectTorrentFile: (path: string) => invoke<AddPreview>('inspect_torrent_file', { path }),
    inspectMagnet: (magnetUri: string) => invoke<AddPreview>('inspect_magnet', { magnetUri }),
    getPreviewFiles: (token: string, offset: number, limit: number) =>
      invoke<PreviewFilePage>('get_preview_files', { token, offset, limit }),
    addPreview: (input: AddPreviewInput) =>
      invoke<TorrentSummary>('add_preview', { ...input }),
    updateSettings: (settings: AppSettings) =>
      invoke<AppSettings>('update_settings', { settings }),
    manageProxyPassword: () => invoke<ProxyCredentialResult>('manage_proxy_password'),
    clearProxyPassword: () => invoke<ProxyCredentialResult>('clear_proxy_password'),
    moveTorrent: (torrentId: string, direction: QueueMove) =>
      invoke<void>('move_torrent', { torrentId, direction }),
    pauseTorrent: (torrentId: string) =>
      invoke<TorrentSummary>('pause_torrent', { torrentId }),
    resumeTorrent: (torrentId: string) =>
      invoke<TorrentSummary>('resume_torrent', { torrentId }),
    cancelTorrent: (torrentId: string) => invoke<void>('cancel_torrent', { torrentId }),
    retryTorrent: (torrentId: string, reuseExisting = false) =>
      invoke<TorrentSummary>('retry_torrent', { torrentId, reuseExisting }),
    removeTorrent: (input: RemoveTorrentInput) =>
      invoke<void>('remove_torrent', { ...input }),
    getTorrentFiles: (torrentId: string, offset: number, limit: number) =>
      invoke<TorrentFilePage>('get_torrent_files', { torrentId, offset, limit })
  };
}
