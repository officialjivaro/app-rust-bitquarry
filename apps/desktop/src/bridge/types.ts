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

export type BridgeRuntime = 'tauri' | 'browser-mock';
export type Unsubscribe = () => void;

export interface BitQuarryBridge {
  readonly runtime: BridgeRuntime;
  getSnapshot(): Promise<AppSnapshot>;
  subscribe(listener: (event: EngineEvent) => void): Promise<Unsubscribe>;
  subscribeDesktop(listener: (event: DesktopEvent) => void): Promise<Unsubscribe>;
  desktopReady(): Promise<number>;
  takeActivationPreview(): Promise<ActivationPreview>;
  openExternalAction(action: ExternalAction): Promise<void>;
  checkForUpdates(): Promise<UpdateCheckResult>;
  downloadUpdate(version: string): Promise<DownloadedUpdateResult>;
  applyUpdate(version: string): Promise<void>;
  chooseTorrentFile(): Promise<string | null>;
  chooseDownloadFolder(defaultPath?: string): Promise<string | null>;
  inspectTorrentFile(path: string): Promise<AddPreview>;
  inspectMagnet(magnetUri: string): Promise<AddPreview>;
  getPreviewFiles(token: string, offset: number, limit: number): Promise<PreviewFilePage>;
  addPreview(input: AddPreviewInput): Promise<TorrentSummary>;
  updateSettings(settings: AppSettings): Promise<AppSettings>;
  manageProxyPassword(): Promise<ProxyCredentialResult>;
  clearProxyPassword(): Promise<ProxyCredentialResult>;
  moveTorrent(torrentId: string, direction: QueueMove): Promise<void>;
  pauseTorrent(torrentId: string): Promise<TorrentSummary>;
  resumeTorrent(torrentId: string): Promise<TorrentSummary>;
  cancelTorrent(torrentId: string): Promise<void>;
  retryTorrent(torrentId: string, reuseExisting?: boolean): Promise<TorrentSummary>;
  removeTorrent(input: RemoveTorrentInput): Promise<void>;
  getTorrentFiles(torrentId: string, offset: number, limit: number): Promise<TorrentFilePage>;
}
