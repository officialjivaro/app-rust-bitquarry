export type TorrentSource = 'torrent-file' | 'magnet';

export type TorrentStatus =
  | 'fetching-metadata'
  | 'queued'
  | 'checking'
  | 'downloading'
  | 'paused'
  | 'completed'
  | 'seeding'
  | 'error';

export interface TorrentSummary {
  id: string;
  name: string;
  source: TorrentSource;
  status: TorrentStatus;
  progress: number;
  downloadedBytes: number;
  totalBytes: number;
  uploadedBytes: number;
  downloadSpeedBps: number;
  uploadSpeedBps: number;
  peersConnected: number;
  etaSeconds: number | null;
  ratio: number;
  addedAt: string;
  savePath: string;
  infoHash: string;
  fileCount: number;
  errorMessage?: string;
}
export interface AggregateStats {
  downloadSpeedBps: number;
  uploadSpeedBps: number;
  peersConnected: number;
  activeTorrents: number;
}

export interface AppSettings {
  defaultDownloadPath: string;
  stopSeedingWhenComplete: boolean;
  theme: Theme;
}

export type Theme = 'dark' | 'light';

export interface AppSnapshot {
  revision: number;
  torrents: TorrentSummary[];
  aggregate: AggregateStats;
  settings: AppSettings;
}

export interface TorrentFile {
  index: number;
  name: string;
  path: string;
  sizeBytes: number;
  downloadedBytes: number;
  selected: boolean;
}

export interface TorrentFilePage {
  torrentId: string;
  offset: number;
  limit: number;
  total: number;
  files: TorrentFile[];
}

export interface EngineAlert {
  code: string;
  message: string;
  details?: unknown;
}

export type EngineEvent =
  | { type: 'snapshot'; data: AppSnapshot }
  | { type: 'alert'; data: EngineAlert };

export interface AddTorrentFileInput {
  path: string;
  destination: string;
}

export interface AddMagnetInput {
  magnetUri: string;
  destination: string;
}

export interface RemoveTorrentInput {
  torrentId: string;
}

export interface DestinationConflict {
  torrentId: string;
  count: number;
  paths: string[];
}

export interface CommandError {
  code: string;
  message: string;
  details?: unknown;
}
