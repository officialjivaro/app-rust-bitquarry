<script lang="ts">
  import type { TorrentFilter } from '../app/app-state.svelte';
  import Icon from './Icon.svelte';
  interface Props { filter: TorrentFilter; searching: boolean; onAddTorrent: () => void; onAddMagnet: () => void }
  let { filter, searching, onAddTorrent, onAddMagnet }: Props = $props();
</script>

<section class="empty-state">
  <span class="empty-icon"><Icon name={searching ? 'search' : filter === 'completed' ? 'completed' : 'download'} size={25} /></span>
  <h2>{searching ? 'No matching downloads' : filter === 'all' ? 'Your quarry is empty' : `No ${filter} downloads`}</h2>
  <p>{searching ? 'Try a different name or destination.' : 'Add a .torrent file or magnet link to begin.'}</p>
  {#if !searching}
    <div><button class="primary" type="button" onclick={onAddTorrent}>Add torrent</button><button type="button" onclick={onAddMagnet}>Paste magnet</button></div>
  {/if}
</section>

<style>
  .empty-state{min-height:330px;display:grid;place-content:center;justify-items:center;padding:40px;text-align:center}.empty-icon{width:58px;height:58px;display:grid;place-items:center;border:1px solid var(--accent-border);border-radius:18px;background:var(--accent-soft);color:var(--accent-text)}h2{margin:17px 0 5px;color:var(--text-strong);font-size:17px}p{margin:0;color:var(--text-faint);font-size:12px}.empty-state div{display:flex;gap:8px;margin-top:19px}.empty-state button{height:36px;padding:0 13px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-default);font-size:11px;font-weight:650}.empty-state button.primary{border-color:transparent;background:var(--accent);color:#fff}
</style>
