<script lang="ts">
  import type { AppSettings, CloseBehavior, SeedingMode, Theme } from '../bridge';
  import Icon from './Icon.svelte';

  interface Props {
    open: boolean;
    settings: AppSettings;
    busy: boolean;
    onClose: () => void;
    onSave: (settings: AppSettings) => Promise<void>;
    onChooseFolder: () => Promise<string | null>;
    updateCheckBusy: boolean;
    onCheckForUpdates: () => void;
  }
  let { open, settings, busy, onClose, onSave, onChooseFolder, updateCheckBusy, onCheckForUpdates }: Props = $props();
  let defaultPath = $state('');
  let downloadLimit = $state('');
  let uploadLimit = $state('100');
  let maxDownloads = $state('3');
  let maxSeeds = $state('5');
  let seedingMode = $state<SeedingMode>('unlimited');
  let ratioLimit = $state('2');
  let timeLimit = $state('60');
  let theme = $state<Theme>('dark');
  let closeBehavior = $state<CloseBehavior>('tray');
  let startWithWindows = $state(false);
  let startMinimized = $state(true);
  let notificationsEnabled = $state(true);
  let hideTorrentNames = $state(false);
  let automaticUpdateChecks = $state(true);
  let validation = $state('');
  let opened = false;

  $effect(() => {
    if (open && !opened) {
      opened = true;
      defaultPath = settings.downloads.defaultPath;
      downloadLimit = settings.bandwidth.downloadLimitKbps?.toString() ?? '';
      uploadLimit = settings.bandwidth.uploadLimitKbps?.toString() ?? '';
      maxDownloads = settings.queue.maxActiveDownloads.toString();
      maxSeeds = settings.queue.maxActiveSeeds.toString();
      seedingMode = settings.seeding.mode;
      ratioLimit = settings.seeding.ratioLimit.toString();
      timeLimit = settings.seeding.timeLimitMinutes.toString();
      theme = settings.appearance.theme;
      closeBehavior = settings.desktop.closeBehavior;
      startWithWindows = settings.desktop.startWithWindows;
      startMinimized = settings.desktop.startMinimized;
      notificationsEnabled = settings.notifications.enabled;
      hideTorrentNames = settings.notifications.hideTorrentNames;
      automaticUpdateChecks = settings.updates.automaticChecks;
      validation = '';
    } else if (!open) {
      opened = false;
    }
  });

  function optionalRate(value: string, label: string) {
    if (!value.trim()) return null;
    const parsed = Number(value);
    if (!Number.isInteger(parsed) || parsed < 1 || parsed > 34_000_000) throw new Error(`${label} must be between 1 and 34,000,000 kbps.`);
    return parsed;
  }

  function integer(value: string, label: string, maximum: number) {
    const parsed = Number(value);
    if (!Number.isInteger(parsed) || parsed < 1 || parsed > maximum) throw new Error(`${label} must be between 1 and ${maximum}.`);
    return parsed;
  }

  async function chooseFolder() {
    const path = await onChooseFolder();
    if (path) defaultPath = path;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    validation = '';
    try {
      if (!defaultPath.trim()) throw new Error('Choose a default download folder.');
      const ratio = Number(ratioLimit);
      if (!Number.isFinite(ratio) || ratio < 0.1 || ratio > 1000) throw new Error('Seed ratio must be between 0.1 and 1000.');
      await onSave({
        version: settings.version,
        downloads: { defaultPath: defaultPath.trim() },
        bandwidth: {
          downloadLimitKbps: optionalRate(downloadLimit, 'Download limit'),
          uploadLimitKbps: optionalRate(uploadLimit, 'Upload limit')
        },
        queue: {
          maxActiveDownloads: integer(maxDownloads, 'Active downloads', 1000),
          maxActiveSeeds: integer(maxSeeds, 'Active seeds', 1000)
        },
        seeding: {
          mode: seedingMode,
          ratioLimit: ratio,
          timeLimitMinutes: integer(timeLimit, 'Seed time', 525_600)
        },
        appearance: { theme },
        desktop: { closeBehavior, startWithWindows, startMinimized },
        notifications: { enabled: notificationsEnabled, hideTorrentNames },
        updates: { automaticChecks: automaticUpdateChecks }
      });
    } catch (error) {
      validation = error instanceof Error ? error.message : 'Could not save settings.';
    }
  }
</script>

{#if open}
  <div class="backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) onClose(); }}>
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="settings-title">
      <header><span><Icon name="settings" size={19} /></span><div><p>BitQuarry</p><h2 id="settings-title">Settings</h2></div><button type="button" aria-label="Close" disabled={busy} onclick={onClose}><Icon name="x" size={16}/></button></header>
      <form onsubmit={submit}>
        <section><h3>Downloads</h3><label>Default folder<div class="folder-field"><input bind:value={defaultPath} /><button type="button" onclick={chooseFolder}>Browse</button></div></label></section>
        <section><h3>Bandwidth</h3><p>Decimal kbps. Leave download blank for unlimited.</p><div class="grid"><label>Download limit<input type="number" min="1" placeholder="Unlimited" bind:value={downloadLimit} /></label><label>Upload limit<input type="number" min="1" placeholder="Unlimited" bind:value={uploadLimit} /></label></div></section>
        <section><h3>Queue</h3><div class="grid"><label>Active downloads<input type="number" min="1" max="1000" bind:value={maxDownloads} /></label><label>Active seeds<input type="number" min="1" max="1000" bind:value={maxSeeds} /></label></div></section>
        <section><h3>Seeding</h3><label>Default policy<select bind:value={seedingMode}><option value="unlimited">Seed indefinitely</option><option value="disabled">Do not seed</option><option value="ratio">Stop at ratio</option><option value="time">Stop after time</option></select></label>{#if seedingMode === 'ratio'}<label>Ratio target<input type="number" min="0.1" step="0.1" bind:value={ratioLimit} /></label>{:else if seedingMode === 'time'}<label>Minutes<input type="number" min="1" bind:value={timeLimit} /></label>{/if}</section>
        <section><h3>Appearance</h3><label>Theme<select bind:value={theme}><option value="dark">Dark</option><option value="light">Light</option></select></label></section>
        <section><h3>Desktop</h3><label>Close button<select bind:value={closeBehavior}><option value="tray">Keep running in the tray</option><option value="quit">Quit BitQuarry</option></select></label><label class="toggle"><input type="checkbox" bind:checked={startWithWindows} /><span>Start BitQuarry with Windows</span></label><label class="toggle"><input type="checkbox" bind:checked={startMinimized} disabled={!startWithWindows} /><span>Start hidden in the tray</span></label></section>
        <section><h3>Notifications</h3><label class="toggle"><input type="checkbox" bind:checked={notificationsEnabled} /><span>Show native desktop notifications</span></label><label class="toggle"><input type="checkbox" bind:checked={hideTorrentNames} disabled={!notificationsEnabled} /><span>Hide torrent names in notifications</span></label></section>
        <section><h3>Updates</h3><label class="toggle"><input type="checkbox" bind:checked={automaticUpdateChecks} /><span>Check automatically when BitQuarry starts</span></label><button class="check-update" type="button" disabled={updateCheckBusy} onclick={onCheckForUpdates}>{updateCheckBusy ? 'Checking…' : 'Check for updates'}</button></section>
        {#if validation}<p class="validation">{validation}</p>{/if}
        <footer><button type="button" disabled={busy} onclick={onClose}>Cancel</button><button class="confirm" type="submit" disabled={busy}>{busy ? 'Saving…' : 'Save settings'}</button></footer>
      </form>
    </div>
  </div>
{/if}

<style>
  .backdrop{position:fixed;z-index:110;inset:0;display:grid;place-items:center;padding:18px;background:var(--backdrop)}.modal{width:min(620px,100%);max-height:calc(100dvh - 36px);display:flex;flex-direction:column;overflow:hidden;border:1px solid var(--border-strong);border-radius:var(--radius-xl);background:var(--surface-overlay);box-shadow:var(--shadow-modal)}header{display:grid;grid-template-columns:42px 1fr auto;align-items:center;gap:11px;padding:17px 20px;border-bottom:1px solid var(--border-subtle)}header>span{width:38px;height:38px;display:grid;place-items:center;border:1px solid var(--accent-border);border-radius:11px;background:var(--accent-soft);color:var(--accent-text)}header p{margin:0;color:var(--text-faint);font-size:9px;text-transform:uppercase;letter-spacing:.1em}h2{margin:2px 0 0;color:var(--text-strong);font-size:16px}header button{width:31px;height:31px;display:grid;place-items:center;border:0;background:transparent;color:var(--text-muted)}form{padding:4px 20px 20px;overflow:auto}section{padding:14px 0;border-bottom:1px solid var(--border-subtle)}h3{margin:0 0 9px;color:var(--text-strong);font-size:11px}section>p{margin:-5px 0 9px;color:var(--text-faint);font-size:9px}.grid{display:grid;grid-template-columns:1fr 1fr;gap:10px}label{display:grid;gap:6px;color:var(--text-muted);font-size:10px;font-weight:650}input,select{width:100%;height:36px;padding:0 10px;border:1px solid var(--border-default);border-radius:var(--radius-md);outline:0;background:var(--surface-input);color:var(--text-strong);font-size:10.5px}.toggle{grid-template-columns:auto 1fr;align-items:center;margin-top:10px}.toggle input{width:16px;height:16px;padding:0}.toggle input:disabled+span{opacity:.5}.folder-field{display:grid;grid-template-columns:1fr auto;gap:7px}.folder-field button,footer button,.check-update{padding:0 12px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-default);font-size:10px;font-weight:650}.check-update{height:34px;margin-top:10px}.validation{color:var(--danger);font-size:10px}footer{display:flex;justify-content:flex-end;gap:8px;margin-top:16px}footer button{height:36px}.confirm{min-width:112px;border-color:transparent!important;background:var(--accent)!important;color:#fff!important}@media(max-width:520px){.grid{grid-template-columns:1fr}}
</style>
