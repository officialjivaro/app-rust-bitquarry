import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';

import type {
  AddMagnetInput,
  AddTorrentFileInput,
  AppSnapshot,
  EngineEvent,
  RemoveTorrentInput,
  TorrentFilePage,
  TorrentSummary
} from './dto';
import type { BitQuarryBridge } from './types';

export const ENGINE_EVENT_NAME = 'bitquarry://engine-event';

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
    addTorrentFile: (input: AddTorrentFileInput) =>
      invoke<TorrentSummary>('add_torrent_file', {
        path: input.path,
        destination: input.destination
      }),
    addMagnet: (input: AddMagnetInput) =>
      invoke<TorrentSummary>('add_magnet', {
        magnetUri: input.magnetUri,
        destination: input.destination
      }),
    pauseTorrent: (torrentId: string) =>
      invoke<TorrentSummary>('pause_torrent', { torrentId }),
    resumeTorrent: (torrentId: string) =>
      invoke<TorrentSummary>('resume_torrent', { torrentId }),
    cancelTorrent: (torrentId: string) => invoke<void>('cancel_torrent', { torrentId }),
    retryTorrent: (torrentId: string, reuseExisting = false) =>
      invoke<TorrentSummary>('retry_torrent', { torrentId, reuseExisting }),
    removeTorrent: (input: RemoveTorrentInput) =>
      invoke<void>('remove_torrent', { torrentId: input.torrentId }),
    getTorrentFiles: (torrentId: string, offset: number, limit: number) =>
      invoke<TorrentFilePage>('get_torrent_files', { torrentId, offset, limit })
  };
}
