import {
  getBridge,
  type AggregateStats,
  type AppSettings,
  type AppSnapshot,
  type BitQuarryBridge,
  type CommandError,
  type DestinationConflict,
  type EngineAlert,
  type EngineEvent,
  type Theme,
  type TorrentFilePage,
  type TorrentSummary,
  type Unsubscribe
} from '../bridge';

export type TorrentFilter = 'all' | 'active' | 'completed';
export type TorrentOperation = 'pause' | 'resume' | 'cancel' | 'retry' | 'remove';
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

const FILE_PAGE_SIZE = 25;
const ACTIVE_STATUSES = new Set(['fetching-metadata', 'queued', 'checking', 'downloading', 'seeding']);
const EMPTY_AGGREGATE: AggregateStats = {
  downloadSpeedBps: 0,
  uploadSpeedBps: 0,
  peersConnected: 0,
  activeTorrents: 0
};
const EMPTY_SETTINGS: AppSettings = {
  defaultDownloadPath: '',
  stopSeedingWhenComplete: true,
  theme: 'dark'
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
  settings = $state<AppSettings>({ ...EMPTY_SETTINGS });
  selectedTorrentId = $state<string | null>(null);
  filter = $state<TorrentFilter>('all');
  searchQuery = $state('');
  theme = $state<Theme>(preferredTheme());
  loading = $state(true);
  fileAddBusy = $state(false);
  magnetSubmitBusy = $state(false);
  magnetModalOpen = $state(false);
  torrentOperations = $state<Record<string, TorrentOperation>>({});
  filePages = $state<Record<string, FilePageState>>({});
  destinationConflicts = $state<Record<string, DestinationConflict>>({});
  reuseConfirmationTorrentId = $state<string | null>(null);
  toasts = $state<Toast[]>([]);

  readonly runtime;
  private readonly bridge: BitQuarryBridge;
  private unsubscribe?: Unsubscribe;
  private toastSequence = 0;
  private snapshotRevision = -1;
  private lifecycleGeneration = 0;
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
    try {
      const snapshot = await this.bridge.getSnapshot();
      if (generation !== this.lifecycleGeneration) return;
      this.applySnapshot(snapshot);
      if (!window.localStorage.getItem('bitquarry-theme')) {
        this.theme = snapshot.settings.theme;
        this.applyTheme(this.theme);
      }
      this.selectedTorrentId ??= this.torrents[0]?.id ?? null;
      if (this.selectedTorrent) void this.loadTorrentFiles(this.selectedTorrent.id);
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
  };

  setFilter = (filter: TorrentFilter) => (this.filter = filter);
  setSearchQuery = (query: string) => (this.searchQuery = query);
  selectTorrent = (id: string | null) => {
    this.selectedTorrentId = id;
    if (this.selectedTorrent) void this.loadTorrentFiles(this.selectedTorrent.id);
  };
  toggleTheme = () => {
    this.theme = this.theme === 'dark' ? 'light' : 'dark';
    this.applyTheme(this.theme);
    window.localStorage.setItem('bitquarry-theme', this.theme);
  };
  openMagnetModal = () => (this.magnetModalOpen = true);
  closeMagnetModal = () => {
    if (!this.magnetSubmitBusy) this.magnetModalOpen = false;
  };
  chooseDownloadFolder = () => this.bridge.chooseDownloadFolder(this.settings.defaultDownloadPath);
  torrentOperation = (id: string) => this.torrentOperations[id];

  addTorrentFile = async () => {
    if (this.fileAddBusy) return;
    this.fileAddBusy = true;
    try {
      const path = await this.bridge.chooseTorrentFile();
      if (!path) return;
      const destination = await this.bridge.chooseDownloadFolder(this.settings.defaultDownloadPath);
      if (!destination) return;
      const torrent = await this.bridge.addTorrentFile({ path, destination });
      this.acceptAddedTorrent(torrent);
      this.notify('success', 'Torrent accepted', `${torrent.name} is now in the queue.`);
    } catch (error) {
      this.notify('error', 'Could not add torrent', errorMessage(error));
    } finally {
      this.fileAddBusy = false;
    }
  };

  addMagnet = async (input: { magnetUri: string; destination: string }) => {
    if (this.magnetSubmitBusy) return;
    this.magnetSubmitBusy = true;
    try {
      const torrent = await this.bridge.addMagnet(input);
      this.acceptAddedTorrent(torrent);
      this.magnetModalOpen = false;
      this.notify('success', 'Magnet accepted', `${torrent.name} is fetching metadata.`);
    } catch (error) {
      this.notify('error', 'Could not add magnet', errorMessage(error));
      throw error;
    } finally {
      this.magnetSubmitBusy = false;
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

  removeTorrent = async (torrent: TorrentSummary) => {
    if (this.torrentOperations[torrent.id]) return;
    this.setTorrentOperation(torrent.id, 'remove');
    try {
      await this.bridge.removeTorrent({ torrentId: torrent.id });
      this.removeTorrentLocally(torrent.id);
      this.notify('info', 'Removed from BitQuarry', torrent.name);
    } catch (error) {
      this.notify('error', 'Could not remove download', errorMessage(error));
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

  private readonly handleEngineEvent = (event: EngineEvent) => {
    if (event.type === 'snapshot') this.applySnapshot(event.data);
    else {
      this.rememberDestinationConflict(event.data);
      this.notify('error', event.data.message, describeDetails(event.data.details));
    }
  };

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
      ? [torrent, ...this.torrents]
      : this.torrents.map((candidate) => (candidate.id === torrent.id ? torrent : candidate));
  }
  private applySnapshot(snapshot: AppSnapshot) {
    if (snapshot.revision <= this.snapshotRevision) return;
    this.snapshotRevision = snapshot.revision;
    const selected = this.selectedTorrentId;
    this.torrents = snapshot.torrents;
    this.aggregate = snapshot.aggregate;
    this.settings = snapshot.settings;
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
