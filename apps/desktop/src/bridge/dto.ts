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

export interface RateLimits {
  downloadLimitKbps: number | null;
  uploadLimitKbps: number | null;
}

export type SeedingPolicy =
  | { mode: 'disabled' }
  | { mode: 'unlimited' }
  | { mode: 'ratio'; ratio: number }
  | { mode: 'time'; minutes: number };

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
  queuePosition: number;
  rateLimits: RateLimits;
  seedingPolicy: SeedingPolicy;
  usesDefaultSeedingPolicy: boolean;
  errorMessage?: string;
}

export interface AggregateStats {
  downloadSpeedBps: number;
  uploadSpeedBps: number;
  peersConnected: number;
  activeTorrents: number;
}

export type Theme = 'dark' | 'light';
export type SeedingMode = 'disabled' | 'unlimited' | 'ratio' | 'time';
export type CloseBehavior = 'tray' | 'quit';
export type DistributionKind = 'portable' | 'installed';
export type ExternalAction = 'jtorrent' | 'downloads' | 'donate' | 'proxies' | 'vpn';
export type UpdateCheckStatus = 'available' | 'up-to-date' | 'busy' | 'throttled';
export type UpdateAction = 'install' | 'open-downloads';
export type NetworkServiceState = 'disabled' | 'pending' | 'active' | 'error';
export type BlocklistState = 'disabled' | 'loaded' | 'last-known-good' | 'error';
export type ProxyHealthState = 'disabled' | 'checking' | 'available' | 'authentication-failed' | 'unreachable';
export type ProtocolEncryptionMode = 'disabled' | 'prefer' | 'require';

export interface NetworkSettings {
  protocolEncryption: ProtocolEncryptionMode;
  incomingConnections: boolean;
  listenPort: number;
  dht: boolean;
  pex: boolean;
  lsd: boolean;
  upnp: boolean;
  natPmp: boolean;
  peerLimitPerTorrent: number;
  peerLimitTotal: number;
  proxy: {
    enabled: boolean;
    strict: boolean;
    host: string;
    port: number;
    username: string;
  };
  blocklist: { enabled: boolean; source: string };
}

export interface NetworkServiceStatus {
  state: NetworkServiceState;
  message: string;
}

export interface NetworkStatus {
  restartRequired: boolean;
  proxyPasswordSaved: boolean;
  proxy: { state: ProxyHealthState; message: string };
  strictProxyActive: boolean;
  incomingConnectionsActive: boolean;
  listenPort: number | null;
  dhtActive: boolean;
  pexActive: boolean;
  lsdActive: boolean;
  udpTrackersActive: boolean;
  blocklist: { state: BlocklistState; entries: number; message: string };
  portMapping: { upnp: NetworkServiceStatus; natPmp: NetworkServiceStatus };
}

export interface ProxyCredentialResult {
  saved: boolean;
  cancelled: boolean;
  restartRequired: boolean;
}

export interface UpdateCheckResult {
  status: UpdateCheckStatus;
  currentVersion: string;
  version?: string;
  notes?: string;
  publishedAt?: string;
  action?: UpdateAction;
}

export interface DownloadedUpdateResult {
  version: string;
  bytes: number;
}

export interface AppSettings {
  version: number;
  downloads: { defaultPath: string };
  bandwidth: RateLimits;
  queue: {
    maxActiveDownloads: number;
    maxActiveSeeds: number;
  };
  seeding: {
    mode: SeedingMode;
    ratioLimit: number;
    timeLimitMinutes: number;
  };
  appearance: { theme: Theme };
  desktop: {
    closeBehavior: CloseBehavior;
    startWithWindows: boolean;
    startMinimized: boolean;
  };
  notifications: {
    enabled: boolean;
    hideTorrentNames: boolean;
  };
  updates: { automaticChecks: boolean };
  network: NetworkSettings;
}

export interface AppSnapshot {
  revision: number;
  torrents: TorrentSummary[];
  aggregate: AggregateStats;
  settings: AppSettings;
  network: NetworkStatus;
  distribution: DistributionKind;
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

export interface AddPreview {
  token: string;
  infoHash: string;
  name: string;
  source: TorrentSource;
  totalBytes: number;
  fileCount: number;
  trackers: string[];
  files: TorrentFile[];
}

export interface ActivationPreview {
  preview: AddPreview | null;
  pending: number;
}

export type DesktopEvent =
  | {
      type: 'activation-queued';
      data: { pending: number; accepted: number; rejected: number };
    }
  | {
      type: 'drag-state';
      data: { active: boolean; itemCount: number };
    }
  | { type: 'open-add-torrent' }
  | { type: 'open-settings' }
  | { type: 'update-available'; data: UpdateCheckResult }
  | { type: 'proxy-health'; data: { state: ProxyHealthState; message: string } };

export interface PreviewFilePage {
  token: string;
  offset: number;
  limit: number;
  total: number;
  files: TorrentFile[];
}

export type FileSelection =
  | { mode: 'all-except'; except: number[] }
  | { mode: 'only'; include: number[] };

export interface AddPreviewInput {
  token: string;
  destination: string;
  selection: FileSelection;
  startPaused: boolean;
  downloadLimitKbps: number | null;
  uploadLimitKbps: number | null;
  seedingPolicy: SeedingPolicy | null;
}

export interface RemoveTorrentInput {
  torrentId: string;
  deleteData: boolean;
  deleteMetainfo: boolean;
}

export type QueueMove = 'up' | 'down';

export interface EngineAlert {
  code: string;
  message: string;
  details?: unknown;
}

export type EngineEvent =
  | { type: 'snapshot'; data: AppSnapshot }
  | { type: 'alert'; data: EngineAlert };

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
