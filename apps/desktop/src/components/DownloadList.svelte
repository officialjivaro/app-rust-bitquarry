<script lang="ts">
  import type { TorrentFilter, TorrentOperation } from '../app/app-state.svelte';
  import type { TorrentSummary } from '../bridge';
  import DownloadCard from './DownloadCard.svelte';
  import EmptyState from './EmptyState.svelte';
  interface Props { torrents: TorrentSummary[]; selectedTorrentId: string | null; filter: TorrentFilter; searching: boolean; loading: boolean; operations: Record<string,TorrentOperation>; onSelect:(torrent:TorrentSummary)=>void; onToggle:(torrent:TorrentSummary)=>void; onCancel:(torrent:TorrentSummary)=>void; onRetry:(torrent:TorrentSummary)=>void; onAddTorrent:()=>void; onAddMagnet:()=>void }
  let { torrents, selectedTorrentId, filter, searching, loading, operations, onSelect, onToggle, onCancel, onRetry, onAddTorrent, onAddMagnet }: Props = $props();
</script>

<section class="queue" aria-label="Downloads" aria-busy={loading}>
  {#if loading}
    {#each [1,2,3] as item}<div class="skeleton" aria-hidden="true"><span></span><span></span><span></span></div>{/each}
  {:else if torrents.length === 0}
    <EmptyState {filter} {searching} {onAddTorrent} {onAddMagnet} />
  {:else}
    {#each torrents as torrent (torrent.id)}
      <DownloadCard {torrent} selected={torrent.id === selectedTorrentId} operation={operations[torrent.id]} {onSelect} {onToggle} {onCancel} {onRetry} />
    {/each}
  {/if}
</section>

<style>
  .queue{display:grid;align-content:start;gap:10px;padding:0 18px 24px 25px}.skeleton{height:132px;padding:20px;display:grid;align-content:center;gap:16px;border:1px solid var(--border-subtle);border-radius:var(--radius-lg);background:var(--surface-card)}.skeleton span{height:10px;border-radius:999px;background:linear-gradient(90deg,var(--surface-sunken),var(--surface-hover),var(--surface-sunken));background-size:200% 100%;animation:shimmer 1.4s linear infinite}.skeleton span:first-child{width:42%}.skeleton span:nth-child(2){height:5px}.skeleton span:last-child{width:67%}@keyframes shimmer{to{background-position:-200% 0}}@media(max-width:680px){.queue{padding:0 12px 18px 16px}}
</style>
