import {
  getBridge,
  type AddPreview,
  type AddPreviewInput,
  type AggregateStats,
  type AppSettings,
  type AppSnapshot,
  type BitQuarryBridge,
  type CommandError,
  type DestinationConflict,
  type DesktopEvent,
  type DistributionKind,
  type EngineAlert,
  type EngineEvent,
  type ExternalAction,
  type NetworkStatus,
  type PreviewFilePage,
  type QueueMove,
  type Theme,
  type UpdateCheckResult,
  type TorrentFilePage,
  type TorrentSummary,
  type Unsubscribe
} from '../bridge';

export type TorrentFilter = 'all' | 'active' | 'completed';
export type TorrentOperation = 'pause' | 'resume' | 'cancel' | 'retry' | 'remove' | 'move';
export type ToastTone = 'success' | 'error' | 'info';

export interface Toast {
  id: number;
  tone: ToastTone;
  title: string;
  message?: string;
}

export interface FilePageState extends TorrentFilePage {
  loading: boolean;
  error?: string;
}

export interface PreviewPageState extends PreviewFilePage {
  loading: boolean;
  error?: string;
}

const FILE_PAGE_SIZE = 25;
const PREVIEW_PAGE_SIZE = 100;
const ACTIVE_STATUSES = new Set(['fetching-metadata', 'queued', 'checking', 'downloading', 'seeding']);
const EMPTY_AGGREGATE: AggregateStats = {
  downloadSpeedBps: 0,
  uploadSpeedBps: 0,
  peersConnected: 0,
  activeTorrents: 0
};
const EMPTY_SETTINGS: AppSettings = {
  version: 4,
  downloads: { defaultPath: '' },
  bandwidth: { downloadLimitKbps: null, uploadLimitKbps: 100 },
  queue: { maxActiveDownloads: 3, maxActiveSeeds: 5 },
  seeding: { mode: 'unlimited', ratioLimit: 2, timeLimitMinutes: 60 },
  appearance: { theme: 'dark' },
  desktop: { closeBehavior: 'tray', startWithWindows: false, startMinimized: true },
  notifications: { enabled: true, hideTorrentNames: false },
  updates: { automaticChecks: true },
  network: {
    protocolEncryption: 'prefer',
    incomingConnections: true,
    listenPort: 49152,
    dht: true,
    pex: true,
    lsd: false,
    upnp: false,
    natPmp: false,
    peerLimitPerTorrent: 80,
    peerLimitTotal: 200,
    proxy: { enabled: false, strict: true, host: '', port: 1080, username: '' },
    blocklist: { enabled: false, source: '' }
  }
};
const EMPTY_NETWORK_STATUS: NetworkStatus = {
  restartRequired: false,
  proxyPasswordSaved: false,
  proxy: { state: 'disabled', message: '' },
  strictProxyActive: false,
  incomingConnectionsActive: true,
  listenPort: 49152,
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

function preferredTheme(): Theme {
  const stored = window.localStorage.getItem('bitquarry-theme');
  if (stored === 'light' || stored === 'dark') return stored;
  return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
}

function describeDetails(details: unknown): string | undefined {
  if (typeof details === 'string') return details;
  if (!details || typeof details !== 'object') return undefined;
  const value = details as Record<string, unknown>;
  const paths = Array.isArray(value.paths)
    ? value.paths.filter((path): path is string => typeof path === 'string')
    : [];
  if (paths.length > 0) {
    const count = typeof value.count === 'number' ? value.count : paths.length;
    const remaining = Math.max(0, count - paths.length);
    return `${paths.join(', ')}${remaining ? ` and ${remaining} more` : ''}`;
  }
  try {
    return JSON.stringify(details);
  } catch {
    return undefined;
  }
}

export function errorMessage(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error instanceof Error) return error.message;
  if (error && typeof error === 'object' && 'message' in error) {
    const commandError = error as CommandError;
    const details = describeDetails(commandError.details);
    return details ? `${String(commandError.message)}: ${details}` : String(commandError.message);
  }
  return 'Something unexpected happened. Please try again.';
}

export class AppState {
  torrents = $state<TorrentSummary[]>([]);
  aggregate = $state<AggregateStats>({ ...EMPTY_AGGREGATE });
  settings = $state<AppSettings>(structuredClone(EMPTY_SETTINGS));
  network = $state<NetworkStatus>(structuredClone(EMPTY_NETWORK_STATUS));
  distribution = $state<DistributionKind>('portable');
  selectedTorrentId = $state<string | null>(null);
  filter = $state<TorrentFilter>('all');
  searchQuery = $state('');
  theme = $state<Theme>(preferredTheme());
  loading = $state(true);
  fileAddBusy = $state(false);
  magnetSubmitBusy = $state(false);
  previewAddBusy = $state(false);
  settingsSaveBusy = $state(false);
  proxyCredentialBusy = $state(false);
  magnetModalOpen = $state(false);
  settingsModalOpen = $state(false);
  helpModalOpen = $state(false);
  addPreview = $state<AddPreview | null>(null);
  previewDestination = $state('');
  previewPage = $state<PreviewPageState | null>(null);
  removalTorrentId = $state<string | null>(null);
  torrentOperations = $state<Record<string, TorrentOperation>>({});
  filePages = $state<Record<string, FilePageState>>({});
  destinationConflicts = $state<Record<string, DestinationConflict>>({});
  reuseConfirmationTorrentId = $state<string | null>(null);
  toasts = $state<Toast[]>([]);
  dragActive = $state(false);
  draggedItemCount = $state(0);
  activationQueueCount = $state(0);
  updateInfo = $state<UpdateCheckResult | null>(null);
  updateDownloaded = $state(false);
  updateCheckBusy = $state(false);
  updateDownloadBusy = $state(false);
  updateApplyBusy = $state(false);

  readonly runtime;
  private readonly bridge: BitQuarryBridge;
  private unsubscribe?: Unsubscribe;
  private desktopUnsubscribe?: Unsubscribe;
  private activationPreviewBusy = false;
  private toastSequence = 0;
  private snapshotRevision = -1;
  private lifecycleGeneration = 0;
  private previewRequestSequence = 0;
  private readonly fileRequestSequence = new Map<string, number>();

  constructor(bridge = getBridge()) {
    this.bridge = bridge;
    this.runtime = bridge.runtime;
  }

  get selectedTorrent(): TorrentSummary | null {
    return this.torrents.find((torrent) => torrent.id === this.selectedTorrentId) ?? null;
  }

  get selectedFilePage(): FilePageState | null {
    return this.selectedTorrentId ? (this.filePages[this.selectedTorrentId] ?? null) : null;
  }

  get removalTorrent(): TorrentSummary | null {
    return this.torrents.find((torrent) => torrent.id === this.removalTorrentId) ?? null;
  }

  get reuseConfirmationTorrent(): TorrentSummary | null {
    return this.torrents.find((torrent) => torrent.id === this.reuseConfirmationTorrentId) ?? null;
  }

  get reuseConfirmationConflict(): DestinationConflict | null {
    return this.reuseConfirmationTorrentId
      ? (this.destinationConflicts[this.reuseConfirmationTorrentId] ?? null)
      : null;
  }

  get filteredTorrents(): TorrentSummary[] {
    const query = this.searchQuery.trim().toLocaleLowerCase();
    return this.torrents.filter((torrent) => {
      const filterMatches =
        this.filter === 'all' ||
        (this.filter === 'active' && ACTIVE_STATUSES.has(torrent.status)) ||
        (this.filter === 'completed' && ['completed', 'seeding'].includes(torrent.status));
      const searchMatches =
        !query ||
        torrent.name.toLocaleLowerCase().includes(query) ||
        torrent.savePath.toLocaleLowerCase().includes(query);
      return filterMatches && searchMatches;
    });
  }

  get counts() {
    return {
      all: this.torrents.length,
      active: this.torrents.filter((torrent) => ACTIVE_STATUSES.has(torrent.status)).length,
      completed: this.torrents.filter((torrent) => ['completed', 'seeding'].includes(torrent.status)).length
    };
  }

  initialize = async () => {
    const generation = ++this.lifecycleGeneration;
    this.applyTheme(this.theme);
    void this.bridge
      .subscribe(this.handleEngineEvent)
      .then((unsubscribe) => {
        if (generation !== this.lifecycleGeneration) return unsubscribe();
        this.unsubscribe?.();
        this.unsubscribe = unsubscribe;
      })
      .catch((error) => {
        if (generation === this.lifecycleGeneration) {
          this.notify('info', 'Live updates are temporarily unavailable', `The queue still loaded. ${errorMessage(error)}`);
        }
      });
    void this.bridge
      .subscribeDesktop(this.handleDesktopEvent)
      .then((unsubscribe) => {
        if (generation !== this.lifecycleGeneration) return unsubscribe();
        this.desktopUnsubscribe?.();
        this.desktopUnsubscribe = unsubscribe;
      })
      .catch((error) => {
        if (generation === this.lifecycleGeneration) {
          this.notify('info', 'Desktop integration is temporarily unavailable', errorMessage(error));
        }
      });
    try {
      const snapshot = await this.bridge.getSnapshot();
      if (generation !== this.lifecycleGeneration) return;
      this.applySnapshot(snapshot);
      if (!window.localStorage.getItem('bitquarry-theme')) {
        this.theme = snapshot.settings.appearance.theme;
        this.applyTheme(this.theme);
      }
      this.selectedTorrentId ??= this.torrents[0]?.id ?? null;
      if (this.selectedTorrent) void this.loadTorrentFiles(this.selectedTorrent.id);
      this.activationQueueCount = await this.bridge.desktopReady();
      if (generation === this.lifecycleGeneration) void this.advanceActivationQueue();
    } catch (error) {
      if (generation === this.lifecycleGeneration) this.notify('error', 'Could not load BitQuarry', errorMessage(error));
    } finally {
      if (generation === this.lifecycleGeneration) this.loading = false;
    }
  };

  destroy = () => {
    this.lifecycleGeneration += 1;
    this.unsubscribe?.();
    this.unsubscribe = undefined;
    this.desktopUnsubscribe?.();
    this.desktopUnsubscribe = undefined;
  };

  setFilter = (filter: TorrentFilter) => (this.filter = filter);
  setSearchQuery = (query: string) => (this.searchQuery = query);
  selectTorrent = (id: string | null) => {
    this.selectedTorrentId = id;
    if (this.selectedTorrent) void this.loadTorrentFiles(this.selectedTorrent.id);
  };
  toggleTheme = () => {
    const previous = this.theme;
    const next = previous === 'dark' ? 'light' : 'dark';
    this.theme = next;
    this.applyTheme(next);
    window.localStorage.setItem('bitquarry-theme', next);
    if (!this.settings.downloads.defaultPath) return;
    const settings = structuredClone(this.settings);
    settings.appearance.theme = next;
    this.settings = settings;
    void this.bridge.updateSettings(settings).catch((error) => {
      this.theme = previous;
      this.applyTheme(previous);
      this.notify('error', 'Could not save theme', errorMessage(error));
    });
  };
  openMagnetModal = () => (this.magnetModalOpen = true);
  closeMagnetModal = () => {
    if (!this.magnetSubmitBusy) this.magnetModalOpen = false;
  };
  openSettings = () => (this.settingsModalOpen = true);
  closeSettings = () => {
    if (!this.settingsSaveBusy) this.settingsModalOpen = false;
  };
  openHelp = () => (this.helpModalOpen = true);
  closeHelp = () => (this.helpModalOpen = false);
  openExternalAction = async (action: ExternalAction) => {
    try {
      await this.bridge.openExternalAction(action);
    } catch (error) {
      this.notify('error', 'Could not open page', errorMessage(error));
    }
  };
  checkForUpdates = async () => {
    if (this.updateCheckBusy) return;
    this.updateCheckBusy = true;
    try {
      const result = await this.bridge.checkForUpdates();
      if (result.status === 'available') {
        this.updateInfo = result;
        this.updateDownloaded = false;
      } else if (result.status === 'up-to-date') {
        this.notify('success', 'BitQuarry is up to date', `You are running v${result.currentVersion}.`);
      } else {
        this.notify('info', 'Update check already running');
      }
    } catch (error) {
      this.notify('error', 'Could not check for updates', errorMessage(error));
    } finally {
      this.updateCheckBusy = false;
    }
  };
  closeUpdate = () => {
    if (!this.updateDownloadBusy && !this.updateApplyBusy) this.updateInfo = null;
  };
  downloadUpdate = async () => {
    const version = this.updateInfo?.version;
    if (!version || this.updateDownloadBusy) return;
    this.updateDownloadBusy = true;
    try {
      await this.bridge.downloadUpdate(version);
      this.updateDownloaded = true;
    } catch (error) {
      this.notify('error', 'Could not download update', errorMessage(error));
    } finally {
      this.updateDownloadBusy = false;
    }
  };
  applyUpdate = async () => {
    const version = this.updateInfo?.version;
    if (!version || !this.updateDownloaded || this.updateApplyBusy) return;
    this.updateApplyBusy = true;
    try {
      await this.bridge.applyUpdate(version);
    } catch (error) {
      this.updateApplyBusy = false;
      this.notify('error', 'Could not install update', errorMessage(error));
    }
  };
  openUpdateDownloads = async () => {
    await this.openExternalAction('downloads');
    this.updateInfo = null;
  };
  chooseDownloadFolder = () => this.bridge.chooseDownloadFolder(this.settings.downloads.defaultPath);
  torrentOperation = (id: string) => this.torrentOperations[id];

  addTorrentFile = async () => {
    if (this.fileAddBusy) return;
    this.fileAddBusy = true;
    try {
      const path = await this.bridge.chooseTorrentFile();
      if (!path) return;
      const preview = await this.bridge.inspectTorrentFile(path);
      this.openAddPreview(preview, this.settings.downloads.defaultPath);
    } catch (error) {
      this.notify('error', 'Could not inspect torrent', errorMessage(error));
    } finally {
      this.fileAddBusy = false;
    }
  };

  addMagnet = async (input: { magnetUri: string; destination: string }) => {
    if (this.magnetSubmitBusy) return;
    this.magnetSubmitBusy = true;
    try {
      const preview = await this.bridge.inspectMagnet(input.magnetUri);
      this.magnetModalOpen = false;
      this.openAddPreview(preview, input.destination);
    } catch (error) {
      this.notify('error', 'Could not inspect magnet', errorMessage(error));
      throw error;
    } finally {
      this.magnetSubmitBusy = false;
    }
  };

  closeAddPreview = () => {
    if (this.previewAddBusy) return;
    this.addPreview = null;
    this.previewPage = null;
    void this.advanceActivationQueue();
  };

  submitAddPreview = async (input: Omit<AddPreviewInput, 'token'>) => {
    const preview = this.addPreview;
    if (!preview || this.previewAddBusy) return;
    this.previewAddBusy = true;
    try {
      const torrent = await this.bridge.addPreview({ ...input, token: preview.token });
      this.acceptAddedTorrent(torrent);
      this.addPreview = null;
      this.previewPage = null;
      this.notify('success', 'Torrent added', `${torrent.name} is now in the queue.`);
    } catch (error) {
      this.notify('error', 'Could not add torrent', errorMessage(error));
      throw error;
    } finally {
      this.previewAddBusy = false;
      if (!this.addPreview) void this.advanceActivationQueue();
    }
  };

  loadPreviewFiles = async (offset = 0) => {
    const preview = this.addPreview;
    if (!preview) return;
    const sequence = ++this.previewRequestSequence;
    this.previewPage = {
      token: preview.token,
      offset,
      limit: PREVIEW_PAGE_SIZE,
      total: preview.fileCount,
      files: this.previewPage?.offset === offset ? this.previewPage.files : [],
      loading: true
    };
    try {
      const page = await this.bridge.getPreviewFiles(preview.token, offset, PREVIEW_PAGE_SIZE);
      if (sequence !== this.previewRequestSequence) return;
      this.previewPage = { ...page, loading: false };
    } catch (error) {
      if (sequence !== this.previewRequestSequence) return;
      this.previewPage = {
        ...(this.previewPage ?? {
          token: preview.token,
          offset,
          limit: PREVIEW_PAGE_SIZE,
          total: preview.fileCount,
          files: []
        }),
        loading: false,
        error: errorMessage(error)
      };
    }
  };

  saveSettings = async (settings: AppSettings) => {
    if (this.settingsSaveBusy) return;
    this.settingsSaveBusy = true;
    try {
      const saved = await this.bridge.updateSettings(settings);
      this.settings = saved;
      this.theme = saved.appearance.theme;
      this.applyTheme(this.theme);
      window.localStorage.setItem('bitquarry-theme', this.theme);
      this.settingsModalOpen = false;
      this.notify('success', 'Settings saved');
    } catch (error) {
      this.notify('error', 'Could not save settings', errorMessage(error));
      throw error;
    } finally {
      this.settingsSaveBusy = false;
    }
  };

  manageProxyPassword = async () => {
    if (this.proxyCredentialBusy) return;
    this.proxyCredentialBusy = true;
    try {
      const result = await this.bridge.manageProxyPassword();
      this.network.proxyPasswordSaved = result.saved;
      this.network.restartRequired = result.restartRequired;
      if (!result.cancelled) this.notify('success', result.saved ? 'Proxy password saved' : 'Proxy password cleared');
    } catch (error) {
      this.notify('error', 'Could not update proxy password', errorMessage(error));
    } finally {
      this.proxyCredentialBusy = false;
    }
  };

  clearProxyPassword = async () => {
    if (this.proxyCredentialBusy) return;
    this.proxyCredentialBusy = true;
    try {
      const result = await this.bridge.clearProxyPassword();
      this.network.proxyPasswordSaved = result.saved;
      this.network.restartRequired = result.restartRequired;
      this.notify('success', 'Proxy password cleared');
    } catch (error) {
      this.notify('error', 'Could not clear proxy password', errorMessage(error));
    } finally {
      this.proxyCredentialBusy = false;
    }
  };

  toggleTorrent = async (torrent: TorrentSummary) => {
    if (this.torrentOperations[torrent.id] || !['paused', 'checking', 'downloading', 'seeding'].includes(torrent.status)) return;
    const operation: TorrentOperation = torrent.status === 'paused' ? 'resume' : 'pause';
    this.setTorrentOperation(torrent.id, operation);
    try {
      const updated = operation === 'resume'
        ? await this.bridge.resumeTorrent(torrent.id)
        : await this.bridge.pauseTorrent(torrent.id);
      this.upsertTorrent(updated);
    } catch (error) {
      this.notify('error', 'Could not update download', errorMessage(error));
    } finally {
      this.clearTorrentOperation(torrent.id);
    }
  };

  cancelTorrent = async (torrent: TorrentSummary) => {
    if (this.torrentOperations[torrent.id]) return;
    this.setTorrentOperation(torrent.id, 'cancel');
    try {
      await this.bridge.cancelTorrent(torrent.id);
      this.removeTorrentLocally(torrent.id);
      this.notify('info', 'Pending download cancelled', torrent.name);
    } catch (error) {
      this.notify('error', 'Could not cancel download', errorMessage(error));
    } finally {
      this.clearTorrentOperation(torrent.id);
    }
  };

  retryTorrent = async (torrent: TorrentSummary) => {
    if (this.destinationConflicts[torrent.id]) {
      this.reuseConfirmationTorrentId = torrent.id;
      return;
    }
    await this.executeRetry(torrent, false);
  };
  closeReuseConfirmation = () => {
    const id = this.reuseConfirmationTorrentId;
    if (!id || !this.torrentOperations[id]) this.reuseConfirmationTorrentId = null;
  };
  confirmReuseExisting = async () => {
    const torrent = this.reuseConfirmationTorrent;
    if (!torrent) return void (this.reuseConfirmationTorrentId = null);
    await this.executeRetry(torrent, true);
    if (!this.torrentOperations[torrent.id]) this.reuseConfirmationTorrentId = null;
  };

  removeTorrent = (torrent: TorrentSummary) => {
    if (!this.torrentOperations[torrent.id]) this.removalTorrentId = torrent.id;
  };
  closeRemoval = () => {
    const id = this.removalTorrentId;
    if (!id || !this.torrentOperations[id]) this.removalTorrentId = null;
  };
  confirmRemoval = async (options: { deleteData: boolean; deleteMetainfo: boolean }) => {
    const torrent = this.removalTorrent;
    if (!torrent || this.torrentOperations[torrent.id]) return;
    this.setTorrentOperation(torrent.id, 'remove');
    try {
      await this.bridge.removeTorrent({ torrentId: torrent.id, ...options });
      this.removeTorrentLocally(torrent.id);
      this.removalTorrentId = null;
      this.notify('info', 'Removed from BitQuarry', torrent.name);
    } catch (error) {
      this.notify('error', 'Could not remove download', errorMessage(error));
    } finally {
      this.clearTorrentOperation(torrent.id);
    }
  };

  moveTorrent = async (torrent: TorrentSummary, direction: QueueMove) => {
    if (this.torrentOperations[torrent.id]) return;
    this.setTorrentOperation(torrent.id, 'move');
    try {
      await this.bridge.moveTorrent(torrent.id, direction);
    } catch (error) {
      this.notify('error', 'Could not reorder download', errorMessage(error));
    } finally {
      this.clearTorrentOperation(torrent.id);
    }
  };

  loadTorrentFiles = async (torrentId: string, offset = 0) => {
    const torrent = this.torrents.find((candidate) => candidate.id === torrentId);
    if (!torrent || torrent.fileCount === 0) {
      this.filePages = {
        ...this.filePages,
        [torrentId]: { torrentId, offset: 0, limit: FILE_PAGE_SIZE, total: 0, files: [], loading: false }
      };
      return;
    }
    const safeOffset = Math.max(0, Math.min(offset, Math.max(0, torrent.fileCount - 1)));
    const sequence = (this.fileRequestSequence.get(torrentId) ?? 0) + 1;
    this.fileRequestSequence.set(torrentId, sequence);
    const previous = this.filePages[torrentId];
    this.filePages = {
      ...this.filePages,
      [torrentId]: {
        torrentId,
        offset: safeOffset,
        limit: FILE_PAGE_SIZE,
        total: torrent.fileCount,
        files: previous?.offset === safeOffset ? previous.files : [],
        loading: true
      }
    };
    try {
      const page = await this.bridge.getTorrentFiles(torrentId, safeOffset, FILE_PAGE_SIZE);
      if (this.fileRequestSequence.get(torrentId) !== sequence) return;
      this.filePages = { ...this.filePages, [torrentId]: { ...page, loading: false } };
    } catch (error) {
      if (this.fileRequestSequence.get(torrentId) !== sequence) return;
      this.filePages = {
        ...this.filePages,
        [torrentId]: {
          ...(this.filePages[torrentId] ?? {
            torrentId,
            offset: safeOffset,
            limit: FILE_PAGE_SIZE,
            total: torrent.fileCount,
            files: []
          }),
          loading: false,
          error: errorMessage(error)
        }
      };
    }
  };
  nextFilePage = () => {
    const page = this.selectedFilePage;
    if (page && page.offset + page.limit < page.total) void this.loadTorrentFiles(page.torrentId, page.offset + page.limit);
  };
  previousFilePage = () => {
    const page = this.selectedFilePage;
    if (page && page.offset > 0) void this.loadTorrentFiles(page.torrentId, Math.max(0, page.offset - page.limit));
  };
  dismissToast = (id: number) => (this.toasts = this.toasts.filter((toast) => toast.id !== id));

  private openAddPreview(preview: AddPreview, destination: string) {
    this.addPreview = preview;
    this.previewDestination = destination;
    this.previewPage = {
      token: preview.token,
      offset: 0,
      limit: PREVIEW_PAGE_SIZE,
      total: preview.fileCount,
      files: preview.files,
      loading: preview.files.length === 0
    };
    if (preview.files.length === 0) void this.loadPreviewFiles(0);
  }

  private readonly handleEngineEvent = (event: EngineEvent) => {
    if (event.type === 'snapshot') this.applySnapshot(event.data);
    else {
      this.rememberDestinationConflict(event.data);
      this.notify('error', event.data.message, describeDetails(event.data.details));
    }
  };

  private readonly handleDesktopEvent = (event: DesktopEvent) => {
    if (event.type === 'open-add-torrent') {
      void this.addTorrentFile();
      return;
    }
    if (event.type === 'open-settings') {
      this.openSettings();
      return;
    }
    if (event.type === 'update-available') {
      this.updateInfo = event.data;
      this.updateDownloaded = false;
      return;
    }
    if (event.type === 'proxy-health') {
      this.network = { ...this.network, proxy: event.data };
      return;
    }
    if (event.type === 'drag-state') {
      this.dragActive = event.data.active;
      this.draggedItemCount = event.data.itemCount;
      return;
    }
    this.activationQueueCount = event.data.pending;
    if (event.data.rejected > 0) {
      this.notify(
        'info',
        'Some items were not added',
        `${event.data.rejected} item${event.data.rejected === 1 ? '' : 's'} did not contain a valid .torrent file or magnet link.`
      );
    }
    void this.advanceActivationQueue();
  };

  private async advanceActivationQueue() {
    if (this.activationPreviewBusy || this.addPreview || this.magnetModalOpen || this.activationQueueCount <= 0) return;
    this.activationPreviewBusy = true;
    try {
      const result = await this.bridge.takeActivationPreview();
      this.activationQueueCount = result.pending;
      if (result.preview) this.openAddPreview(result.preview, this.settings.downloads.defaultPath);
      else if (result.pending > 0) void this.advanceActivationQueue();
    } catch (error) {
      this.notify('error', 'Could not inspect activated torrent', errorMessage(error));
      try {
        this.activationQueueCount = await this.bridge.desktopReady();
      } catch {
        this.activationQueueCount = 0;
      }
    } finally {
      this.activationPreviewBusy = false;
      if (!this.addPreview && this.activationQueueCount > 0) void this.advanceActivationQueue();
    }
  }

  private async executeRetry(torrent: TorrentSummary, reuseExisting: boolean) {
    if (this.torrentOperations[torrent.id]) return;
    this.setTorrentOperation(torrent.id, 'retry');
    try {
      const updated = await this.bridge.retryTorrent(torrent.id, reuseExisting);
      this.upsertTorrent(updated);
      this.clearDestinationConflict(torrent.id);
      this.notify('info', 'Trying again', torrent.name);
    } catch (error) {
      this.notify('error', 'Could not retry download', errorMessage(error));
    } finally {
      this.clearTorrentOperation(torrent.id);
    }
  }

  private acceptAddedTorrent(torrent: TorrentSummary) {
    this.upsertTorrent(torrent);
    this.selectedTorrentId = torrent.id;
    this.filter = 'all';
    void this.loadTorrentFiles(torrent.id);
  }
  private upsertTorrent(torrent: TorrentSummary) {
    const index = this.torrents.findIndex((candidate) => candidate.id === torrent.id);
    this.torrents = index === -1
      ? [...this.torrents, torrent].sort((left, right) => left.queuePosition - right.queuePosition)
      : this.torrents.map((candidate) => (candidate.id === torrent.id ? torrent : candidate));
  }
  private applySnapshot(snapshot: AppSnapshot) {
    if (snapshot.revision <= this.snapshotRevision) return;
    this.snapshotRevision = snapshot.revision;
    const selected = this.selectedTorrentId;
    this.torrents = snapshot.torrents;
    this.aggregate = snapshot.aggregate;
    this.settings = snapshot.settings;
    this.network = snapshot.network;
    this.distribution = snapshot.distribution;
    if (selected && !snapshot.torrents.some((torrent) => torrent.id === selected)) {
      this.selectedTorrentId = snapshot.torrents[0]?.id ?? null;
    }
  }
  private setTorrentOperation(id: string, operation: TorrentOperation) {
    this.torrentOperations = { ...this.torrentOperations, [id]: operation };
  }
  private clearTorrentOperation(id: string) {
    const { [id]: _removed, ...remaining } = this.torrentOperations;
    this.torrentOperations = remaining;
  }
  private rememberDestinationConflict(alert: EngineAlert) {
    if (alert.code.replaceAll('-', '_').toLocaleLowerCase() !== 'destination_conflict' || !alert.details || typeof alert.details !== 'object') return;
    const details = alert.details as Record<string, unknown>;
    if (typeof details.torrentId !== 'string') return;
    const paths = Array.isArray(details.paths)
      ? details.paths.filter((path): path is string => typeof path === 'string')
      : [];
    this.destinationConflicts = {
      ...this.destinationConflicts,
      [details.torrentId]: {
        torrentId: details.torrentId,
        count: typeof details.count === 'number' ? details.count : paths.length,
        paths
      }
    };
  }
  private clearDestinationConflict(id: string) {
    const { [id]: _removed, ...remaining } = this.destinationConflicts;
    this.destinationConflicts = remaining;
  }
  private removeTorrentLocally(id: string) {
    this.torrents = this.torrents.filter((torrent) => torrent.id !== id);
    const { [id]: _removed, ...remainingPages } = this.filePages;
    this.filePages = remainingPages;
    this.fileRequestSequence.delete(id);
    this.clearDestinationConflict(id);
    if (this.reuseConfirmationTorrentId === id) this.reuseConfirmationTorrentId = null;
    if (this.removalTorrentId === id) this.removalTorrentId = null;
    if (this.selectedTorrentId === id) this.selectedTorrentId = this.torrents[0]?.id ?? null;
  }
  private applyTheme(theme: Theme) {
    document.documentElement.dataset.theme = theme;
    document.documentElement.style.colorScheme = theme;
    document
      .querySelector('meta[name="theme-color"]')
      ?.setAttribute('content', theme === 'dark' ? '#0c1018' : '#f4f6fa');
  }
  private notify(tone: ToastTone, title: string, message?: string) {
    const id = ++this.toastSequence;
    this.toasts = [...this.toasts, { id, tone, title, message }].slice(-3);
    window.setTimeout(() => this.dismissToast(id), 4800);
  }
}

export const appState = new AppState();
