<script lang="ts">
  import { onMount } from 'svelte';
  import { appState } from './app/app-state.svelte';
  import type { TorrentSummary } from './bridge';
  import DownloadList from './components/DownloadList.svelte';
  import DropOverlay from './components/DropOverlay.svelte';
  import AddPreviewModal from './components/AddPreviewModal.svelte';
  import Inspector from './components/Inspector.svelte';
  import HelpModal from './components/HelpModal.svelte';
  import MagnetModal from './components/MagnetModal.svelte';
  import ReuseExistingModal from './components/ReuseExistingModal.svelte';
  import RemovalModal from './components/RemovalModal.svelte';
  import SettingsModal from './components/SettingsModal.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import ToastStack from './components/ToastStack.svelte';
  import Toolbar from './components/Toolbar.svelte';
  import UpdateDialog from './components/UpdateDialog.svelte';

  let mobileInspectorOpen = $state(false);

  onMount(() => {
    void appState.initialize();
    return appState.destroy;
  });

  function selectTorrent(torrent: TorrentSummary) {
    appState.selectTorrent(torrent.id);
    mobileInspectorOpen = true;
  }

  function closeInspector() {
    mobileInspectorOpen = false;
    appState.selectTorrent(null);
  }

  function handleKeyboard(event: KeyboardEvent) {
    if (event.defaultPrevented) return;

    if (event.key === 'Escape') {
      if (appState.removalTorrentId) appState.closeRemoval();
      else if (appState.updateInfo) appState.closeUpdate();
      else if (appState.reuseConfirmationTorrentId) appState.closeReuseConfirmation();
      else if (appState.addPreview) appState.closeAddPreview();
      else if (appState.helpModalOpen) appState.closeHelp();
      else if (appState.settingsModalOpen) appState.closeSettings();
      else if (appState.magnetModalOpen) appState.closeMagnetModal();
      else if (mobileInspectorOpen) closeInspector();
      return;
    }

    if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
    const key = event.key.toLocaleLowerCase();

    if (key === 'l') {
      event.preventDefault();
      appState.openMagnetModal();
    } else if (key === 'o') {
      event.preventDefault();
      void appState.addTorrentFile();
    }
  }
</script>

<svelte:window onkeydown={handleKeyboard} />

<a class="skip-link" href="#download-queue">Skip to downloads</a>

<div class="app-shell">
  <Sidebar
    activeFilter={appState.filter}
    counts={appState.counts}
    runtime={appState.runtime}
    onSelect={appState.setFilter}
  />

  <main class="workspace">
    <Toolbar
      searchQuery={appState.searchQuery}
      theme={appState.theme}
      addTorrentBusy={appState.fileAddBusy}
      onSearch={appState.setSearchQuery}
      onAddTorrent={() => void appState.addTorrentFile()}
      onAddMagnet={appState.openMagnetModal}
      onToggleTheme={appState.toggleTheme}
      onOpenSettings={appState.openSettings}
      onOpenHelp={appState.openHelp}
    />

    <div class="content-grid">
      <div class="queue-pane" id="download-queue" tabindex="-1">
        <DownloadList
          torrents={appState.filteredTorrents}
          selectedTorrentId={appState.selectedTorrentId}
          filter={appState.filter}
          searching={Boolean(appState.searchQuery.trim())}
          loading={appState.loading}
          operations={appState.torrentOperations}
          onSelect={selectTorrent}
          onToggle={(torrent) => void appState.toggleTorrent(torrent)}
          onCancel={(torrent) => void appState.cancelTorrent(torrent)}
          onRetry={(torrent) => void appState.retryTorrent(torrent)}
          onAddTorrent={() => void appState.addTorrentFile()}
          onAddMagnet={appState.openMagnetModal}
        />
      </div>

      <button
        class:visible={mobileInspectorOpen && appState.selectedTorrent !== null}
        class="inspector-scrim"
        type="button"
        aria-label="Close download details"
        tabindex={mobileInspectorOpen ? 0 : -1}
        onclick={closeInspector}
      ></button>

      <div class:open={mobileInspectorOpen && appState.selectedTorrent !== null} class="inspector-panel">
        <Inspector
          torrent={appState.selectedTorrent}
          filePage={appState.selectedFilePage}
          operation={appState.selectedTorrent ? appState.torrentOperation(appState.selectedTorrent.id) : undefined}
          onClose={closeInspector}
          onToggle={(torrent) => void appState.toggleTorrent(torrent)}
          onCancel={(torrent) => void appState.cancelTorrent(torrent)}
          onRetry={(torrent) => void appState.retryTorrent(torrent)}
          onRemove={(torrent) => void appState.removeTorrent(torrent)}
          onMove={(torrent, direction) => void appState.moveTorrent(torrent, direction)}
          onPreviousFiles={appState.previousFilePage}
          onNextFiles={appState.nextFilePage}
          onReloadFiles={(torrentId, offset) => void appState.loadTorrentFiles(torrentId, offset)}
        />
      </div>
    </div>

    <StatusBar aggregate={appState.aggregate} />
  </main>
</div>

{#if appState.activationQueueCount > 0 && !appState.addPreview}
  <div class="activation-queue" role="status">
    {appState.activationQueueCount} torrent{appState.activationQueueCount === 1 ? '' : 's'} waiting
  </div>
{/if}

{#if appState.network.strictProxyActive && (appState.network.proxy.state === 'authentication-failed' || appState.network.proxy.state === 'unreachable')}
  <div class="proxy-alert" role="alert">
    <strong>Strict proxy unavailable</strong>
    <span>{appState.network.proxy.message} Torrent and update networking remains stopped rather than falling back directly.</span>
    <button type="button" onclick={appState.openSettings}>Open settings</button>
  </div>
{/if}

<DropOverlay active={appState.dragActive} itemCount={appState.draggedItemCount} />

<MagnetModal
  open={appState.magnetModalOpen}
  defaultDestination={appState.settings.downloads.defaultPath}
  busy={appState.magnetSubmitBusy}
  onClose={appState.closeMagnetModal}
  onSubmit={appState.addMagnet}
  onChooseFolder={appState.chooseDownloadFolder}
/>

<UpdateDialog
  update={appState.updateInfo}
  downloaded={appState.updateDownloaded}
  downloadBusy={appState.updateDownloadBusy}
  applyBusy={appState.updateApplyBusy}
  onClose={appState.closeUpdate}
  onDownload={() => void appState.downloadUpdate()}
  onApply={() => void appState.applyUpdate()}
  onOpenDownloads={() => void appState.openUpdateDownloads()}
/>

<AddPreviewModal
  preview={appState.addPreview}
  page={appState.previewPage}
  defaultDestination={appState.previewDestination}
  busy={appState.previewAddBusy}
  onClose={appState.closeAddPreview}
  onSubmit={appState.submitAddPreview}
  onChooseFolder={appState.chooseDownloadFolder}
  onLoadPage={(offset) => void appState.loadPreviewFiles(offset)}
/>

<SettingsModal
  open={appState.settingsModalOpen}
  settings={appState.settings}
  networkStatus={appState.network}
  busy={appState.settingsSaveBusy}
  proxyCredentialBusy={appState.proxyCredentialBusy}
  onClose={appState.closeSettings}
  onSave={appState.saveSettings}
  onChooseFolder={appState.chooseDownloadFolder}
  onManageProxyPassword={() => void appState.manageProxyPassword()}
  onClearProxyPassword={() => void appState.clearProxyPassword()}
  updateCheckBusy={appState.updateCheckBusy}
  onCheckForUpdates={() => void appState.checkForUpdates()}
/>

<HelpModal
  open={appState.helpModalOpen}
  onClose={appState.closeHelp}
  onOpenAction={(action) => void appState.openExternalAction(action)}
/>

<RemovalModal
  torrent={appState.removalTorrent}
  busy={appState.removalTorrent ? Boolean(appState.torrentOperation(appState.removalTorrent.id)) : false}
  onClose={appState.closeRemoval}
  onConfirm={(options) => void appState.confirmRemoval(options)}
/>

<ReuseExistingModal
  open={appState.reuseConfirmationTorrentId !== null}
  torrent={appState.reuseConfirmationTorrent}
  conflict={appState.reuseConfirmationConflict}
  busy={appState.reuseConfirmationTorrentId
    ? Boolean(appState.torrentOperation(appState.reuseConfirmationTorrentId))
    : false}
  onClose={appState.closeReuseConfirmation}
  onConfirm={() => void appState.confirmReuseExisting()}
/>

<ToastStack toasts={appState.toasts} onDismiss={appState.dismissToast} />

<style>
  .app-shell {
    position: relative;
    isolation: isolate;
    width: 100%;
    height: 100dvh;
    display: grid;
    grid-template-columns: 208px minmax(0, 1fr);
    background: var(--app-bg);
    overflow: hidden;
  }

  .workspace {
    position: relative;
    min-width: 0;
    min-height: 0;
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    overflow: hidden;
  }

  .activation-queue {
    position: fixed;
    z-index: 90;
    right: 16px;
    bottom: 42px;
    padding: 7px 10px;
    border: 1px solid var(--accent-border);
    border-radius: 999px;
    background: var(--surface-overlay);
    color: var(--accent-text);
    box-shadow: var(--shadow-panel);
    font-size: 10px;
    font-weight: 700;
  }

  .proxy-alert {
    position: fixed;
    z-index: 89;
    top: 12px;
    left: 50%;
    width: min(620px, calc(100vw - 32px));
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
    padding: 9px 11px;
    border: 1px solid color-mix(in srgb, var(--danger) 48%, var(--border-default));
    border-radius: var(--radius-lg);
    background: var(--surface-overlay);
    color: var(--text-default);
    box-shadow: var(--shadow-panel);
    font-size: 10px;
  }

  .proxy-alert strong { color: var(--danger); }
  .proxy-alert span { color: var(--text-muted); }
  .proxy-alert button {
    height: 28px;
    padding: 0 9px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    color: var(--text-default);
    font-size: 9px;
    font-weight: 700;
  }

  .workspace::before {
    content: '';
    position: absolute;
    z-index: -1;
    top: -220px;
    left: 12%;
    width: 520px;
    height: 420px;
    border-radius: 50%;
    background: var(--ambient-glow);
    filter: blur(20px);
    pointer-events: none;
  }

  .content-grid {
    position: relative;
    min-width: 0;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(390px, 1fr) 316px;
    overflow: hidden;
  }

  .queue-pane {
    min-width: 0;
    min-height: 0;
    overflow-x: hidden;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
  }

  .queue-pane:focus {
    outline: none;
  }

  .inspector-panel {
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .inspector-scrim {
    display: none;
  }

  @media (max-width: 980px) {
    .content-grid {
      grid-template-columns: minmax(0, 1fr);
    }

    .inspector-panel {
      position: fixed;
      z-index: 65;
      top: 0;
      right: 0;
      width: min(370px, calc(100vw - 40px));
      height: 100dvh;
      border-left: 1px solid var(--border-strong);
      box-shadow: var(--shadow-panel);
      transform: translateX(calc(100% + 16px));
      visibility: hidden;
      transition: transform 210ms ease, visibility 210ms;
    }

    .inspector-panel.open {
      transform: translateX(0);
      visibility: visible;
    }

    .inspector-scrim {
      position: fixed;
      z-index: 60;
      inset: 0;
      display: block;
      border: 0;
      background: var(--backdrop-light);
      opacity: 0;
      visibility: hidden;
      transition: opacity 180ms ease, visibility 180ms;
    }

    .inspector-scrim.visible {
      opacity: 1;
      visibility: visible;
    }
  }

  @media (max-width: 800px) {
    .app-shell {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: 70px minmax(0, 1fr);
    }

    .workspace {
      height: calc(100dvh - 70px);
    }
  }

  @media (max-width: 460px) {
    .inspector-panel {
      width: calc(100vw - 18px);
    }
    .proxy-alert { grid-template-columns: 1fr auto; }
    .proxy-alert span { grid-column: 1 / -1; grid-row: 2; }
  }
</style>
