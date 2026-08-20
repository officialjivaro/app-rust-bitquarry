import type {
  AddPreview,
  AddPreviewInput,
  AppSettings,
  AppSnapshot,
  EngineEvent,
  PreviewFilePage,
  QueueMove,
  RemoveTorrentInput,
  TorrentFilePage,
  TorrentSummary
} from './dto';

export type BridgeRuntime = 'tauri' | 'browser-mock';
export type Unsubscribe = () => void;

export interface BitQuarryBridge {
  readonly runtime: BridgeRuntime;
  getSnapshot(): Promise<AppSnapshot>;
  subscribe(listener: (event: EngineEvent) => void): Promise<Unsubscribe>;
  chooseTorrentFile(): Promise<string | null>;
  chooseDownloadFolder(defaultPath?: string): Promise<string | null>;
  inspectTorrentFile(path: string): Promise<AddPreview>;
  inspectMagnet(magnetUri: string): Promise<AddPreview>;
  getPreviewFiles(token: string, offset: number, limit: number): Promise<PreviewFilePage>;
  addPreview(input: AddPreviewInput): Promise<TorrentSummary>;
  updateSettings(settings: AppSettings): Promise<AppSettings>;
  moveTorrent(torrentId: string, direction: QueueMove): Promise<void>;
  pauseTorrent(torrentId: string): Promise<TorrentSummary>;
  resumeTorrent(torrentId: string): Promise<TorrentSummary>;
  cancelTorrent(torrentId: string): Promise<void>;
  retryTorrent(torrentId: string, reuseExisting?: boolean): Promise<TorrentSummary>;
  removeTorrent(input: RemoveTorrentInput): Promise<void>;
  getTorrentFiles(torrentId: string, offset: number, limit: number): Promise<TorrentFilePage>;
}
