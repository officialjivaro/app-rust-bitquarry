import type {
  AddMagnetInput,
  AddTorrentFileInput,
  AppSnapshot,
  EngineEvent,
  RemoveTorrentInput,
  TorrentFile,
  TorrentFilePage,
  TorrentSummary
} from './dto';
import type { BitQuarryBridge } from './types';

const GIB = 1024 ** 3;
const MIB = 1024 ** 2;

function mockFiles(prefix: string, sizes: number[], progress: number): TorrentFile[] {
  return sizes.map((sizeBytes, index) => ({
    index,
    name: `${prefix} ${String(index + 1).padStart(2, '0')}.bin`,
    path: `${prefix}/${prefix} ${String(index + 1).padStart(2, '0')}.bin`,
    sizeBytes,
    downloadedBytes: Math.round(sizeBytes * progress),
    selected: true
  }));
}
const initialFiles: Record<string, TorrentFile[]> = {
  'tq-cosmos-archive': mockFiles('Cosmos Archive', [3.4 * GIB, 4.1 * GIB, 4.5 * GIB], 0.684),
  'tq-open-blueprints': mockFiles('Blueprints', [410 * MIB, 720 * MIB, 826 * MIB], 0.312),
  'tq-night-skies': mockFiles('Night Skies', [1.2 * GIB, 1.04 * GIB, 1.18 * GIB], 1),
  'tq-stalled-magnet': []
};

const initialTorrents: TorrentSummary[] = [
  {
    id: 'tq-cosmos-archive',
    name: 'Cosmos Image Archive',
    source: 'torrent-file',
    status: 'downloading',
    progress: 0.684,
    downloadedBytes: 8.21 * GIB,
    totalBytes: 12 * GIB,
    uploadedBytes: 736 * MIB,
    downloadSpeedBps: 4.8 * MIB,
    uploadSpeedBps: 428032,
    peersConnected: 22,
    etaSeconds: 258,
    ratio: 0.087,
    addedAt: '2026-08-11T04:32:00.000Z',
    savePath: 'C:\\Users\\Demo\\Downloads',
    infoHash: '7f3bb738fd42f4ad31569c14a7b84bba96de5e76',
    fileCount: 3
  },
  {
    id: 'tq-open-blueprints',
    name: 'Open Architecture Blueprints',
    source: 'magnet',
    status: 'paused',
    progress: 0.312,
    downloadedBytes: 612 * MIB,
    totalBytes: 1.91 * GIB,
    uploadedBytes: 48 * MIB,
    downloadSpeedBps: 0,
    uploadSpeedBps: 0,
    peersConnected: 0,
    etaSeconds: null,
    ratio: 0.078,
    addedAt: '2026-08-11T03:09:00.000Z',
    savePath: 'C:\\Users\\Demo\\Downloads',
    infoHash: 'e4c769d32f56fa6c75bdc39e3e953a2fdd785c71',
    fileCount: 3
  },
  {
    id: 'tq-night-skies',
    name: 'Night Skies — Public Dataset',
    source: 'torrent-file',
    status: 'completed',
    progress: 1,
    downloadedBytes: 3.42 * GIB,
    totalBytes: 3.42 * GIB,
    uploadedBytes: 1.14 * GIB,
    downloadSpeedBps: 0,
    uploadSpeedBps: 0,
    peersConnected: 0,
    etaSeconds: 0,
    ratio: 0.333,
    addedAt: '2026-08-10T22:15:00.000Z',
    savePath: 'C:\\Users\\Demo\\Downloads',
    infoHash: '3218a499f9662b888c732e32bba8f7c638d70ddf',
    fileCount: 3
  },
  {
    id: 'tq-stalled-magnet',
    name: 'Unavailable test swarm',
    source: 'magnet',
    status: 'error',
    progress: 0,
    downloadedBytes: 0,
    totalBytes: 0,
    uploadedBytes: 0,
    downloadSpeedBps: 0,
    uploadSpeedBps: 0,
    peersConnected: 0,
    etaSeconds: null,
    ratio: 0,
    addedAt: '2026-08-11T05:22:00.000Z',
    savePath: 'C:\\Users\\Demo\\Downloads',
    infoHash: '96c70f2d451e1b912f9add592f7892f39e94fb05',
    fileCount: 0,
    errorMessage: 'Metadata lookup timed out. Check your connection, then retry.'
  }
];

function clone<T>(value: T): T {
  return structuredClone(value);
}

function aggregate(torrents: TorrentSummary[]) {
  return torrents.reduce(
    (total, torrent) => ({
      downloadSpeedBps: total.downloadSpeedBps + torrent.downloadSpeedBps,
      uploadSpeedBps: total.uploadSpeedBps + torrent.uploadSpeedBps,
      peersConnected: total.peersConnected + torrent.peersConnected,
      activeTorrents:
        total.activeTorrents +
        Number(['downloading', 'fetching-metadata', 'checking', 'queued', 'seeding'].includes(torrent.status))
    }),
    { downloadSpeedBps: 0, uploadSpeedBps: 0, peersConnected: 0, activeTorrents: 0 }
  );
}

export function createMockBridge(): BitQuarryBridge {
  let torrents = clone(initialTorrents);
  const files = clone(initialFiles);
  let revision = 1;
  let sequence = 1;
  const listeners = new Set<(event: EngineEvent) => void>();

  const snapshot = (): AppSnapshot => ({
    revision,
    torrents: clone(torrents),
    aggregate: aggregate(torrents),
    settings: {
      defaultDownloadPath: 'C:\\Users\\Demo\\Downloads',
      stopSeedingWhenComplete: true,
      theme: 'dark'
    }
  });
  const publish = () => {
    revision += 1;
    const event: EngineEvent = { type: 'snapshot', data: snapshot() };
    listeners.forEach((listener) => listener(clone(event)));
  };
  const find = (id: string) => {
    const torrent = torrents.find((candidate) => candidate.id === id);
    if (!torrent) throw new Error(`Download ${id} no longer exists.`);
    return torrent;
  };

  return {
    runtime: 'browser-mock',
    async getSnapshot() {
      return snapshot();
    },
    async subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    async chooseTorrentFile() {
      return 'C:\\Users\\Demo\\Desktop\\Open Terrain Collection.torrent';
    },
    async chooseDownloadFolder() {
      return 'C:\\Users\\Demo\\Downloads';
    },
    async addTorrentFile(input: AddTorrentFileInput) {
      const id = `tq-local-${sequence++}`;
      const torrent: TorrentSummary = {
        id,
        name: input.path.split(/[\\/]/).at(-1)?.replace(/\.torrent$/i, '') || 'New torrent',
        source: 'torrent-file',
        status: 'queued',
        progress: 0,
        downloadedBytes: 0,
        totalBytes: 0,
        uploadedBytes: 0,
        downloadSpeedBps: 0,
        uploadSpeedBps: 0,
        peersConnected: 0,
        etaSeconds: null,
        ratio: 0,
        addedAt: new Date().toISOString(),
        savePath: input.destination,
        infoHash: `a18d97c8c4366036b26cc79f41f6d20f${String(sequence).padStart(8, '0')}`,
        fileCount: 0
      };
      torrents = [torrent, ...torrents];
      files[id] = [];
      publish();
      return clone(torrent);
    },
    async addMagnet(input: AddMagnetInput) {
      const query = new URLSearchParams(input.magnetUri.slice(input.magnetUri.indexOf('?') + 1));
      const id = `tq-magnet-${sequence++}`;
      const torrent: TorrentSummary = {
        id,
        name: query.get('dn')?.trim() || 'Fetching magnet metadata…',
        source: 'magnet',
        status: 'fetching-metadata',
        progress: 0,
        downloadedBytes: 0,
        totalBytes: 0,
        uploadedBytes: 0,
        downloadSpeedBps: 0,
        uploadSpeedBps: 0,
        peersConnected: 0,
        etaSeconds: null,
        ratio: 0,
        addedAt: new Date().toISOString(),
        savePath: input.destination,
        infoHash: query.getAll('xt')[0]?.split(':').at(-1) ?? 'pending',
        fileCount: 0
      };
      torrents = [torrent, ...torrents];
      files[id] = [];
      publish();
      return clone(torrent);
    },
    async pauseTorrent(id) {
      const torrent = find(id);
      torrent.status = 'paused';
      torrent.downloadSpeedBps = 0;
      torrent.uploadSpeedBps = 0;
      torrent.peersConnected = 0;
      torrent.etaSeconds = null;
      publish();
      return clone(torrent);
    },
    async resumeTorrent(id) {
      const torrent = find(id);
      torrent.status = torrent.progress >= 1 ? 'seeding' : 'downloading';
      torrent.downloadSpeedBps = torrent.progress >= 1 ? 0 : 3.4 * MIB;
      torrent.uploadSpeedBps = 245760;
      torrent.peersConnected = 11;
      publish();
      return clone(torrent);
    },
    async cancelTorrent(id) {
      const torrent = find(id);
      if (!['fetching-metadata', 'queued'].includes(torrent.status)) {
        throw new Error('Only pending downloads can be cancelled.');
      }
      torrents = torrents.filter((candidate) => candidate.id !== id);
      delete files[id];
      publish();
    },
    async retryTorrent(id) {
      const torrent = find(id);
      torrent.status = torrent.source === 'magnet' ? 'fetching-metadata' : 'queued';
      delete torrent.errorMessage;
      publish();
      return clone(torrent);
    },
    async removeTorrent(input: RemoveTorrentInput) {
      torrents = torrents.filter((candidate) => candidate.id !== input.torrentId);
      delete files[input.torrentId];
      publish();
    },
    async getTorrentFiles(id, offset, limit): Promise<TorrentFilePage> {
      find(id);
      const allFiles = files[id] ?? [];
      const safeOffset = Math.max(0, Math.min(Math.trunc(offset), allFiles.length));
      const safeLimit = Math.max(1, Math.min(Math.trunc(limit), 100));
      return {
        torrentId: id,
        offset: safeOffset,
        limit: safeLimit,
        total: allFiles.length,
        files: clone(allFiles.slice(safeOffset, safeOffset + safeLimit))
      };
    }
  };
}
