import type {
  AddMagnetInput,
  AddTorrentFileInput,
  AppSnapshot,
  EngineEvent,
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
  addTorrentFile(input: AddTorrentFileInput): Promise<TorrentSummary>;
  addMagnet(input: AddMagnetInput): Promise<TorrentSummary>;
  pauseTorrent(torrentId: string): Promise<TorrentSummary>;
  resumeTorrent(torrentId: string): Promise<TorrentSummary>;
  cancelTorrent(torrentId: string): Promise<void>;
  retryTorrent(torrentId: string, reuseExisting?: boolean): Promise<TorrentSummary>;
  removeTorrent(input: RemoveTorrentInput): Promise<void>;
  getTorrentFiles(torrentId: string, offset: number, limit: number): Promise<TorrentFilePage>;
}
