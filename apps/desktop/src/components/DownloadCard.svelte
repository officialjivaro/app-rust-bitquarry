<script lang="ts">
  import type { TorrentOperation } from '../app/app-state.svelte';
  import type { TorrentSummary } from '../bridge';
  import { formatBytes, formatEta, formatPercent, formatSpeed, statusLabel } from '../lib/format';
  import Icon from './Icon.svelte';

  interface Props {
    torrent: TorrentSummary;
    selected: boolean;
    operation?: TorrentOperation;
    onSelect: (torrent: TorrentSummary) => void;
    onToggle: (torrent: TorrentSummary) => void;
    onCancel: (torrent: TorrentSummary) => void;
    onRetry: (torrent: TorrentSummary) => void;
  }
  let { torrent, selected, operation, onSelect, onToggle, onCancel, onRetry }: Props = $props();
  let pending = $derived(['fetching-metadata', 'queued'].includes(torrent.status));
  let toggleable = $derived(['paused', 'checking', 'downloading', 'seeding'].includes(torrent.status));
</script>

<article class:error={torrent.status === 'error'} class:selected class="download-card">
  <button class="download-main" type="button" aria-pressed={selected} onclick={() => onSelect(torrent)}>
    <div class="card-topline">
      <div class="name-stack"><span class:magnet={torrent.source === 'magnet'} class="source-icon"><Icon name={torrent.source === 'magnet' ? 'magnet' : 'file'} size={16} /></span><div><h3>{torrent.name}</h3><p>{formatBytes(torrent.downloadedBytes)} of {formatBytes(torrent.totalBytes)}</p></div></div>
      <span class:danger={torrent.status === 'error'} class:success={torrent.status === 'completed'} class="status">{statusLabel(torrent.status)}</span>
    </div>
    <div class="progress-row"><div class="progress-track"><span style={`width:${Math.min(100, Math.max(0, torrent.progress * 100))}%`}></span></div><strong>{formatPercent(torrent.progress)}</strong></div>
    <div class="metrics"><span><Icon name="download" size={13} />{formatSpeed(torrent.downloadSpeedBps)}</span><span><Icon name="upload" size={13} />{formatSpeed(torrent.uploadSpeedBps)}</span><span><Icon name="peers" size={13} />{torrent.peersConnected}</span><span>ETA {formatEta(torrent.etaSeconds)}</span></div>
  </button>
  <div class="card-action">
    {#if torrent.status === 'error'}
      <button type="button" aria-label={`Retry ${torrent.name}`} disabled={Boolean(operation)} onclick={() => onRetry(torrent)}><Icon name="retry" size={16} /></button>
    {:else if pending}
      <button type="button" aria-label={`Cancel ${torrent.name}`} disabled={Boolean(operation)} onclick={() => onCancel(torrent)}><Icon name="x" size={16} /></button>
    {:else if toggleable}
      <button type="button" aria-label={`${torrent.status === 'paused' ? 'Resume' : 'Pause'} ${torrent.name}`} disabled={Boolean(operation)} onclick={() => onToggle(torrent)}><Icon name={torrent.status === 'paused' ? 'play' : 'pause'} size={16} /></button>
    {/if}
  </div>
</article>

<style>
  .download-card{position:relative;display:grid;grid-template-columns:minmax(0,1fr) 42px;min-width:0;overflow:hidden;border:1px solid var(--border-subtle);border-radius:var(--radius-lg);background:var(--surface-card);box-shadow:var(--shadow-card);transition:var(--duration-fast)}.download-card:hover{transform:translateY(-1px);border-color:var(--border-strong);background:var(--surface-card-hover)}.download-card.selected{border-color:var(--accent-border-strong);background:var(--surface-selected);box-shadow:0 0 0 1px var(--accent-ring),var(--shadow-card)}.download-card.error{border-color:var(--danger-border)}.download-main{min-width:0;padding:16px 12px 15px 17px;border:0;background:transparent;color:inherit;text-align:left}.card-topline{display:flex;align-items:flex-start;justify-content:space-between;gap:12px}.name-stack{display:flex;gap:10px;min-width:0}.source-icon{width:30px;height:30px;display:grid;flex:none;place-items:center;border:1px solid var(--accent-border);border-radius:9px;background:var(--accent-soft);color:var(--accent-text)}.source-icon.magnet{color:var(--cyan-text);border-color:var(--cyan-border);background:var(--cyan-soft)}h3{max-width:min(42vw,600px);margin:0;overflow:hidden;color:var(--text-strong);font-size:13px;font-weight:650;line-height:1.35;text-overflow:ellipsis;white-space:nowrap}.name-stack p{margin:4px 0 0;color:var(--text-faint);font-size:10.5px}.status{min-height:23px;padding:3px 8px;border:1px solid var(--border-subtle);border-radius:999px;background:var(--surface-sunken);color:var(--text-faint);font-size:9px;font-weight:650}.status.success{color:var(--success);border-color:var(--success-border);background:var(--success-soft)}.status.danger{color:var(--danger);border-color:var(--danger-border);background:var(--danger-soft)}.progress-row{display:grid;grid-template-columns:minmax(0,1fr) 43px;align-items:center;gap:10px;margin-top:14px}.progress-track{height:5px;overflow:hidden;border-radius:999px;background:var(--progress-track)}.progress-track span{display:block;height:100%;border-radius:inherit;background:linear-gradient(90deg,var(--accent),var(--accent-bright));box-shadow:0 0 12px var(--accent-glow)}.progress-row strong{color:var(--text-default);font-family:var(--font-mono);font-size:10px;text-align:right}.metrics{display:flex;gap:16px;margin-top:10px;color:var(--text-faint);font-size:9.5px}.metrics span{display:inline-flex;align-items:center;gap:4px}.card-action{display:flex;align-items:center;justify-content:center;border-left:1px solid var(--border-subtle)}.card-action button{width:30px;height:30px;display:grid;place-items:center;border:1px solid var(--border-default);border-radius:9px;background:var(--surface-raised);color:var(--text-muted)}.card-action button:hover{color:var(--accent-text);border-color:var(--accent-border);background:var(--accent-soft)}.card-action button:disabled{opacity:.45}
  @media(max-width:560px){.metrics span:nth-child(n+3){display:none}h3{max-width:52vw}}
</style>
