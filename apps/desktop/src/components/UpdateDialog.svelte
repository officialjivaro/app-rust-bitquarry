<script lang="ts">
  import type { UpdateCheckResult } from '../bridge';
  import Icon from './Icon.svelte';

  interface Props {
    update: UpdateCheckResult | null;
    downloaded: boolean;
    downloadBusy: boolean;
    applyBusy: boolean;
    onClose: () => void;
    onDownload: () => void;
    onApply: () => void;
    onOpenDownloads: () => void;
  }

  let { update, downloaded, downloadBusy, applyBusy, onClose, onDownload, onApply, onOpenDownloads }: Props = $props();
</script>

{#if update?.status === 'available' && update.version}
  <div class="backdrop" role="presentation">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="update-title">
      <span class="mark"><Icon name="download" size={22} /></span>
      <p class="eyebrow">Update available</p>
      <h2 id="update-title">BitQuarry v{update.version}</h2>
      <p class="version">Currently installed: v{update.currentVersion}</p>
      {#if update.notes}<div class="notes">{update.notes}</div>{/if}

      {#if update.action === 'open-downloads'}
        <p class="explanation">Portable builds stay portable. Download the new version from the official BitQuarry hub when you are ready.</p>
        <div class="actions"><button type="button" onclick={onClose}>Later</button><button class="primary" type="button" onclick={onOpenDownloads}>Open downloads</button></div>
      {:else if downloaded}
        <p class="explanation">The update was downloaded and its BitQuarry signature is valid. Installing will close and restart BitQuarry.</p>
        <div class="actions"><button type="button" disabled={applyBusy} onclick={onClose}>Later</button><button class="primary" type="button" disabled={applyBusy} onclick={onApply}>{applyBusy ? 'Preparing…' : 'Install and restart'}</button></div>
      {:else}
        <p class="explanation">Download the signed update now. BitQuarry will ask again before installing or restarting.</p>
        <div class="actions"><button type="button" disabled={downloadBusy} onclick={onClose}>Later</button><button class="primary" type="button" disabled={downloadBusy} onclick={onDownload}>{downloadBusy ? 'Downloading and verifying…' : 'Download update'}</button></div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .backdrop{position:fixed;z-index:125;inset:0;display:grid;place-items:center;padding:18px;background:var(--backdrop)}.dialog{width:min(470px,100%);padding:24px;border:1px solid var(--border-strong);border-radius:var(--radius-xl);background:var(--surface-overlay);box-shadow:var(--shadow-modal)}.mark{width:44px;height:44px;display:grid;place-items:center;margin-bottom:14px;border:1px solid var(--accent-border);border-radius:13px;background:var(--accent-soft);color:var(--accent-text)}.eyebrow{margin:0;color:var(--accent-text);font-size:9px;font-weight:720;letter-spacing:.11em;text-transform:uppercase}h2{margin:4px 0 0;color:var(--text-strong);font-size:20px}.version{margin:5px 0 0;color:var(--text-faint);font-size:9.5px}.notes{max-height:150px;margin-top:16px;padding:12px;overflow:auto;white-space:pre-wrap;border:1px solid var(--border-subtle);border-radius:var(--radius-md);background:var(--surface-input);color:var(--text-muted);font-size:10px;line-height:1.55}.explanation{margin:16px 0 0;color:var(--text-muted);font-size:10.5px;line-height:1.55}.actions{display:flex;justify-content:flex-end;gap:8px;margin-top:20px}.actions button{min-width:86px;height:36px;padding:0 13px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-default);font-size:10px;font-weight:650}.actions .primary{min-width:130px;border-color:transparent;background:var(--accent);color:#fff}.actions button:disabled{opacity:.55}
</style>
