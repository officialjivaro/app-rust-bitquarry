import type { TorrentSummary } from '../bridge';

export function torrentFixture(overrides: Partial<TorrentSummary> = {}): TorrentSummary {
  return {
    id: '0123456789abcdef0123456789abcdef01234567',
    name: 'Test torrent',
    source: 'torrent-file',
    status: 'downloading',
    progress: 0.5,
    downloadedBytes: 512,
    totalBytes: 1024,
    uploadedBytes: 64,
    downloadSpeedBps: 100,
    uploadSpeedBps: 10,
    peersConnected: 3,
    etaSeconds: 5,
    ratio: 0.125,
    addedAt: '2026-08-11T00:00:00Z',
    savePath: 'C:\\Downloads',
    infoHash: '0123456789abcdef0123456789abcdef01234567',
    fileCount: 1,
    queuePosition: 0,
    rateLimits: { downloadLimitKbps: null, uploadLimitKbps: null },
    seedingPolicy: { mode: 'unlimited' },
    usesDefaultSeedingPolicy: true,
    ...overrides
  };
}
