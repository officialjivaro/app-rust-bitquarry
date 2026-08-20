<script lang="ts">
  import type { BridgeRuntime } from '../bridge';
  import type { TorrentFilter } from '../app/app-state.svelte';
  import BrandMark from './BrandMark.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    activeFilter: TorrentFilter;
    counts: Record<TorrentFilter, number>;
    runtime: BridgeRuntime;
    onSelect: (filter: TorrentFilter) => void;
  }

  let { activeFilter, counts, runtime, onSelect }: Props = $props();
  const filters: Array<{ id: TorrentFilter; label: string; icon: 'all' | 'active' | 'completed' }> = [
    { id: 'all', label: 'All downloads', icon: 'all' },
    { id: 'active', label: 'Active', icon: 'active' },
    { id: 'completed', label: 'Completed', icon: 'completed' }
  ];
</script>

<aside class="sidebar" aria-label="Download filters">
  <div class="brand">
    <BrandMark />
    <div class="brand-copy"><strong>BitQuarry</strong><span>Lightweight downloader</span></div>
  </div>
  <nav class="nav-list">
    {#each filters as filter}
      <button class:active={activeFilter === filter.id} type="button" onclick={() => onSelect(filter.id)}>
        <span class="nav-icon"><Icon name={filter.icon} size={17} /></span>
        <span class="nav-label">{filter.label}</span>
        <span class="nav-count">{counts[filter.id]}</span>
      </button>
    {/each}
  </nav>
  <div class="sidebar-foot">
    <span class:online={runtime === 'tauri'}></span>
    <div><strong>{runtime === 'tauri' ? 'Native engine' : 'Preview mode'}</strong><small>BitTorrent v1 · Portable</small></div>
  </div>
</aside>

<style>
  .sidebar{height:100dvh;min-width:0;padding:22px 15px 16px;display:flex;flex-direction:column;background:var(--sidebar-bg);border-right:1px solid var(--border-subtle)}
  .brand{display:flex;align-items:center;gap:11px;padding:0 8px 27px}.brand-copy{display:grid;min-width:0}.brand-copy strong{font-size:17px;font-weight:700;letter-spacing:-.025em;color:var(--text-strong)}.brand-copy span{font-size:11px;color:var(--text-faint);white-space:nowrap}
  .nav-list{display:grid;gap:5px}.nav-list button{display:grid;grid-template-columns:29px minmax(0,1fr) auto;align-items:center;gap:5px;width:100%;min-height:42px;padding:6px 9px;border:1px solid transparent;border-radius:var(--radius-md);background:transparent;color:var(--text-muted);text-align:left;transition:var(--duration-fast)}.nav-list button:hover{color:var(--text-strong);background:var(--surface-hover)}.nav-list button.active{color:var(--accent-text);border-color:var(--accent-border);background:var(--accent-soft)}
  .nav-icon{display:grid;place-items:center}.nav-label{overflow:hidden;font-size:13px;font-weight:600;text-overflow:ellipsis;white-space:nowrap}.nav-count{min-width:23px;padding:2px 6px;border-radius:999px;background:var(--surface-raised);color:var(--text-faint);font-size:11px;line-height:16px;text-align:center}.active .nav-count{color:var(--accent-text);background:var(--accent-count-bg)}
  .sidebar-foot{margin-top:auto;display:flex;align-items:center;gap:9px;padding:12px 8px 2px;color:var(--text-faint)}.sidebar-foot>span{width:7px;height:7px;border-radius:50%;background:var(--warning);box-shadow:0 0 0 3px var(--warning-soft)}.sidebar-foot>span.online{background:var(--success);box-shadow:0 0 0 3px var(--success-soft)}.sidebar-foot div{display:grid}.sidebar-foot strong{font-size:10px;font-weight:650;color:var(--text-muted)}.sidebar-foot small{font-size:9px}
  @media(max-width:800px){.sidebar{height:70px;padding:10px 14px;display:grid;grid-template-columns:auto 1fr auto;align-items:center;border-right:0;border-bottom:1px solid var(--border-subtle)}.brand{padding:0}.brand-copy span,.sidebar-foot{display:none}.nav-list{display:flex;justify-content:flex-end}.nav-list button{width:auto;min-height:38px;grid-template-columns:22px auto auto}.nav-label{display:none}}
</style>
