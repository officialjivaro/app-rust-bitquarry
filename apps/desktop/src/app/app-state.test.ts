import { vi } from 'vitest';

import { createMockBridge } from '../bridge/mock';
import type { BitQuarryBridge, EngineEvent, NetworkSettings, NetworkStatus, TorrentFilePage } from '../bridge';
import { torrentFixture } from '../test/fixtures';
import { AppState } from './app-state.svelte';

beforeEach(() => window.localStorage.clear());

const networkSettings: NetworkSettings = {
  protocolEncryption: 'prefer',
  incomingConnections: true,
  listenPort: 52143,
  dht: true,
  pex: true,
  lsd: false,
  upnp: false,
  natPmp: false,
  peerLimitPerTorrent: 80,
  peerLimitTotal: 200,
  proxy: { enabled: false, strict: true, host: '', port: 1080, username: '' },
  blocklist: { enabled: false, source: '' }
};
const networkStatus: NetworkStatus = {
  restartRequired: false,
  proxyPasswordSaved: false,
  proxy: { state: 'disabled', message: '' },
  strictProxyActive: false,
  incomingConnectionsActive: true,
  listenPort: 52143,
  dhtActive: true,
  pexActive: true,
  lsdActive: false,
  udpTrackersActive: true,
  blocklist: { state: 'disabled', entries: 0, message: '' },
  portMapping: {
    upnp: { state: 'disabled', message: '' },
    natPmp: { state: 'disabled', message: '' }
  }
};

test('loads the queue and derives filter counts', async () => {
  const state = new AppState(createMockBridge());
  await state.initialize();
  expect(state.loading).toBe(false);
  expect(state.torrents).toHaveLength(4);
  expect(state.counts).toEqual({ all: 4, active: 1, completed: 1 });
  state.destroy();
});

test('filters downloads by status and search text', async () => {
  const state = new AppState(createMockBridge());
  await state.initialize();
  state.setFilter('completed');
  expect(state.filteredTorrents.map((torrent) => torrent.name)).toEqual(['Night Skies — Public Dataset']);
  state.setFilter('all');
  state.setSearchQuery('blueprints');
  expect(state.filteredTorrents.map((torrent) => torrent.name)).toEqual(['Open Architecture Blueprints']);
  state.destroy();
});

test('adds a torrent without blocking unrelated state', async () => {
  const state = new AppState(createMockBridge());
  await state.initialize();
  await state.addTorrentFile();
  expect(state.fileAddBusy).toBe(false);
  expect(state.addPreview?.name).toBe('Open Terrain Collection');
  await state.submitAddPreview({
    destination: state.settings.downloads.defaultPath,
    selection: { mode: 'all-except', except: [] },
    startPaused: false,
    downloadLimitKbps: null,
    uploadLimitKbps: null,
    seedingPolicy: null
  });
  expect(state.selectedTorrent?.name).toBe('Open Terrain Collection');
  state.destroy();
});

test('presents activated torrents sequentially without replacing the current preview', async () => {
  const bridge: BitQuarryBridge = {
    ...createMockBridge(),
    desktopReady: vi.fn(async () => 2),
    takeActivationPreview: vi
      .fn()
      .mockResolvedValueOnce({
        preview: {
          token: 'activation-1',
          infoHash: '0123456789abcdef0123456789abcdef01234567',
          name: 'First activation',
          source: 'torrent-file',
          totalBytes: 100,
          fileCount: 1,
          trackers: [],
          files: [{ index: 0, name: 'first.bin', path: 'first.bin', sizeBytes: 100, downloadedBytes: 0, selected: true }]
        },
        pending: 1
      })
      .mockResolvedValueOnce({
        preview: {
          token: 'activation-2',
          infoHash: '89abcdef0123456789abcdef0123456789abcdef',
          name: 'Second activation',
          source: 'torrent-file',
          totalBytes: 200,
          fileCount: 1,
          trackers: [],
          files: [{ index: 0, name: 'second.bin', path: 'second.bin', sizeBytes: 200, downloadedBytes: 0, selected: true }]
        },
        pending: 0
      })
  };
  const state = new AppState(bridge);
  await state.initialize();
  await vi.waitFor(() => expect(state.addPreview?.name).toBe('First activation'));
  state.closeAddPreview();
  await vi.waitFor(() => expect(state.addPreview?.name).toBe('Second activation'));
  expect(bridge.takeActivationPreview).toHaveBeenCalledTimes(2);
  state.destroy();
});

test('ignores an older snapshot delivered after a newer one', async () => {
  const listeners = new Set<(event: EngineEvent) => void>();
  const bridge: BitQuarryBridge = {
    ...createMockBridge(),
    getSnapshot: vi.fn(async () => ({
      revision: 5,
      torrents: [],
      aggregate: { downloadSpeedBps: 0, uploadSpeedBps: 0, peersConnected: 0, activeTorrents: 0 },
      network: networkStatus,
      distribution: 'portable' as const,
      settings: {
        version: 4,
        downloads: { defaultPath: 'C:\\Downloads' },
        bandwidth: { downloadLimitKbps: null, uploadLimitKbps: 100 },
        queue: { maxActiveDownloads: 3, maxActiveSeeds: 5 },
        seeding: { mode: 'unlimited' as const, ratioLimit: 2, timeLimitMinutes: 60 },
        appearance: { theme: 'dark' as const },
        desktop: { closeBehavior: 'tray' as const, startWithWindows: false, startMinimized: true },
        notifications: { enabled: true, hideTorrentNames: false },
        updates: { automaticChecks: true },
        network: networkSettings
      }
    })),
    subscribe: vi.fn(async (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    })
  };
  const state = new AppState(bridge);
  await state.initialize();
  listeners.forEach((listener) => listener({
    type: 'snapshot',
    data: {
      revision: 4,
      torrents: [],
      aggregate: { downloadSpeedBps: 99, uploadSpeedBps: 0, peersConnected: 0, activeTorrents: 1 },
      network: networkStatus,
      distribution: 'portable',
      settings: {
        version: 4,
        downloads: { defaultPath: 'D:\\Wrong' },
        bandwidth: { downloadLimitKbps: null, uploadLimitKbps: 100 },
        queue: { maxActiveDownloads: 3, maxActiveSeeds: 5 },
        seeding: { mode: 'unlimited', ratioLimit: 2, timeLimitMinutes: 60 },
        appearance: { theme: 'dark' },
        desktop: { closeBehavior: 'tray', startWithWindows: false, startMinimized: true },
        notifications: { enabled: true, hideTorrentNames: false },
        updates: { automaticChecks: true },
        network: networkSettings
      }
    }
  }));
  expect(state.aggregate.downloadSpeedBps).toBe(0);
  expect(state.settings.downloads.defaultPath).toBe('C:\\Downloads');
  state.destroy();
});

test('persists theme changes and updates the document', () => {
  const state = new AppState(createMockBridge());
  expect(state.theme).toBe('dark');
  state.toggleTheme();
  expect(state.theme).toBe('light');
  expect(window.localStorage.getItem('bitquarry-theme')).toBe('light');
  expect(document.documentElement.dataset.theme).toBe('light');
  expect(document.documentElement.style.colorScheme).toBe('light');
  state.destroy();
});

test('stores only proxy credential status in frontend state', async () => {
  const state = new AppState(createMockBridge());
  await state.initialize();
  expect(JSON.stringify(state.settings)).not.toContain('password');
  await state.manageProxyPassword();
  expect(state.network.proxyPasswordSaved).toBe(true);
  expect(state.network.restartRequired).toBe(true);
  expect(JSON.stringify(state.settings)).not.toContain('password');
  await state.clearProxyPassword();
  expect(state.network.proxyPasswordSaved).toBe(false);
  state.destroy();
});

test('requires explicit confirmation before reusing conflicting files', async () => {
  const base = createMockBridge();
  const retryTorrent = vi.fn(base.retryTorrent);
  let listener: ((event: EngineEvent) => void) | undefined;
  const bridge: BitQuarryBridge = {
    ...base,
    retryTorrent,
    subscribe: vi.fn(async (next) => {
      listener = next;
      return () => {
        listener = undefined;
      };
    })
  };
  const state = new AppState(bridge);
  await state.initialize();
  listener?.({
    type: 'alert',
    data: {
      code: 'destination_conflict',
      message: 'Existing data needs confirmation.',
      details: { torrentId: 'tq-stalled-magnet', count: 2, paths: ['existing.bin'] }
    }
  });
  const torrent = state.torrents.find((candidate) => candidate.id === 'tq-stalled-magnet');
  expect(torrent).toBeDefined();
  await state.retryTorrent(torrent!);
  expect(state.reuseConfirmationTorrentId).toBe(torrent!.id);
  expect(state.reuseConfirmationConflict).toEqual({
    torrentId: torrent!.id,
    count: 2,
    paths: ['existing.bin']
  });
  expect(retryTorrent).not.toHaveBeenCalled();
  state.destroy();
});

test('ignores a stale file page that completes after a newer request', async () => {
  const resolvers: Array<(page: TorrentFilePage) => void> = [];
  const bridge: BitQuarryBridge = {
    ...createMockBridge(),
    getTorrentFiles: vi.fn(
      () => new Promise<TorrentFilePage>((resolve) => resolvers.push(resolve))
    )
  };
  const state = new AppState(bridge);
  const torrent = torrentFixture({ fileCount: 30 });
  state.torrents = [torrent];

  const first = state.loadTorrentFiles(torrent.id, 0);
  const second = state.loadTorrentFiles(torrent.id, 25);
  expect(resolvers).toHaveLength(2);
  resolvers[1]!({ torrentId: torrent.id, offset: 25, limit: 25, total: 30, files: [] });
  await second;
  resolvers[0]!({ torrentId: torrent.id, offset: 0, limit: 25, total: 30, files: [] });
  await first;

  expect(state.filePages[torrent.id]?.offset).toBe(25);
  state.destroy();
});

test('formats structured command errors without leaking object syntax', async () => {
  const bridge: BitQuarryBridge = {
    ...createMockBridge(),
    chooseTorrentFile: vi.fn(async () => {
      throw {
        code: 'destination_conflict',
        message: 'Existing data found',
        details: { count: 3, paths: ['one.bin', 'two.bin'] }
      };
    })
  };
  const state = new AppState(bridge);
  await state.addTorrentFile();
  expect(state.toasts.at(-1)).toMatchObject({
    tone: 'error',
    title: 'Could not inspect torrent',
    message: 'Existing data found: one.bin, two.bin and 1 more'
  });
  state.destroy();
});

test('requires separate download and install actions for an installed update', async () => {
  const base = createMockBridge();
  const checkForUpdates = vi.fn(async () => ({
    status: 'available' as const,
    currentVersion: '0.5.0',
    version: '0.5.0',
    notes: 'Fixture release notes',
    action: 'install' as const
  }));
  const downloadUpdate = vi.fn(base.downloadUpdate);
  const applyUpdate = vi.fn(base.applyUpdate);
  const state = new AppState({ ...base, checkForUpdates, downloadUpdate, applyUpdate });

  await state.checkForUpdates();
  expect(state.updateInfo?.version).toBe('0.5.0');
  expect(state.updateDownloaded).toBe(false);
  expect(applyUpdate).not.toHaveBeenCalled();

  await state.downloadUpdate();
  expect(downloadUpdate).toHaveBeenCalledWith('0.5.0');
  expect(state.updateDownloaded).toBe(true);
  expect(applyUpdate).not.toHaveBeenCalled();

  await state.applyUpdate();
  expect(applyUpdate).toHaveBeenCalledWith('0.5.0');
  state.destroy();
});
