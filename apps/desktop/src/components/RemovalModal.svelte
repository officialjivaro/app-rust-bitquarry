<script lang="ts">
  import type { TorrentSummary } from '../bridge';
  import { formatBytes } from '../lib/format';
  import Icon from './Icon.svelte';
  interface Props { torrent: TorrentSummary | null; busy: boolean; onClose:()=>void; onConfirm:(options:{deleteData:boolean;deleteMetainfo:boolean})=>void }
  let { torrent, busy, onClose, onConfirm }: Props = $props();
  let deleteData=$state(false); let deleteMetainfo=$state(false); let lastId='';
  $effect(()=>{if(torrent && torrent.id!==lastId){lastId=torrent.id;deleteData=false;deleteMetainfo=false;}});
</script>

{#if torrent}
  <div class="backdrop" role="presentation" onclick={(event)=>{if(event.target===event.currentTarget)onClose()}}>
    <div class="modal" role="alertdialog" aria-modal="true" aria-labelledby="remove-title">
      <header><span><Icon name="trash" size={19}/></span><div><p>Remove torrent</p><h2 id="remove-title" title={torrent.name}>{torrent.name}</h2></div></header>
      <div class="body"><p>Remove this entry from BitQuarry. Downloaded files are kept unless you explicitly select permanent deletion.</p><div class="facts"><span>{formatBytes(torrent.totalBytes)}</span><span>{torrent.fileCount} file{torrent.fileCount===1?'':'s'}</span><span title={torrent.savePath}>{torrent.savePath}</span></div><label class:danger={deleteData}><input type="checkbox" bind:checked={deleteData}/><span><strong>Permanently delete downloaded files</strong><small>This cannot be undone. Empty torrent subfolders will also be removed.</small></span></label><label><input type="checkbox" bind:checked={deleteMetainfo}/><span><strong>Delete BitQuarry’s managed .torrent copy</strong><small>Your original .torrent file is never deleted.</small></span></label></div>
      <footer><button type="button" disabled={busy} onclick={onClose}>Cancel</button><button class:danger={deleteData} class="confirm" type="button" disabled={busy} onclick={()=>onConfirm({deleteData,deleteMetainfo})}>{busy?'Removing…':deleteData?'Delete permanently':'Remove'}</button></footer>
    </div>
  </div>
{/if}

<style>
  .backdrop{position:fixed;z-index:115;inset:0;display:grid;place-items:center;padding:20px;background:var(--backdrop)}.modal{width:min(520px,100%);overflow:hidden;border:1px solid var(--border-strong);border-radius:var(--radius-xl);background:var(--surface-overlay);box-shadow:var(--shadow-modal)}header{display:grid;grid-template-columns:42px 1fr;align-items:center;gap:11px;padding:18px 20px;border-bottom:1px solid var(--border-subtle)}header>span{width:38px;height:38px;display:grid;place-items:center;border:1px solid var(--danger-border);border-radius:11px;background:var(--danger-soft);color:var(--danger)}header p{margin:0;color:var(--text-faint);font-size:9px;text-transform:uppercase;letter-spacing:.1em}h2{max-width:420px;margin:2px 0 0;overflow:hidden;color:var(--text-strong);font-size:15px;text-overflow:ellipsis;white-space:nowrap}.body{padding:17px 20px}.body>p{margin:0 0 12px;color:var(--text-muted);font-size:10.5px;line-height:1.5}.facts{display:grid;gap:3px;margin-bottom:14px;padding:10px;border-radius:var(--radius-md);background:var(--surface-sunken);color:var(--text-faint);font-size:9px}.facts span:last-child{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}label{display:grid;grid-template-columns:auto 1fr;align-items:start;gap:9px;margin-top:9px;padding:11px;border:1px solid var(--border-default);border-radius:var(--radius-md);color:var(--text-default)}label.danger{border-color:var(--danger-border);background:var(--danger-soft)}label input{margin-top:2px}label span{display:grid}label strong{font-size:10px}label small{margin-top:3px;color:var(--text-faint);font-size:9px;line-height:1.4}footer{display:flex;justify-content:flex-end;gap:8px;padding:0 20px 20px}footer button{height:36px;padding:0 13px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-default);font-size:10px;font-weight:650}.confirm{min-width:104px;border-color:transparent;background:var(--accent);color:#fff}.confirm.danger{background:var(--danger)}
</style>
