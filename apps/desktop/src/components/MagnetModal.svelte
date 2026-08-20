<script lang="ts">
  import Icon from './Icon.svelte';
  interface Props { open:boolean; defaultDestination:string; busy:boolean; onClose:()=>void; onSubmit:(input:{magnetUri:string;destination:string})=>Promise<void>; onChooseFolder:()=>Promise<string|null> }
  let { open, defaultDestination, busy, onClose, onSubmit, onChooseFolder }: Props = $props();
  let magnetUri=$state(''); let destination=$state(''); let validation=$state('');
  $effect(()=>{if(open){destination ||= defaultDestination; validation='';}});
  function validate(){if(!/^magnet:\?xt=urn:btih:/i.test(magnetUri.trim())) return 'Enter a BitTorrent v1 magnet link.'; if(!destination.trim()) return 'Choose a download folder.'; return ''}
  async function submit(event:SubmitEvent){event.preventDefault(); validation=validate(); if(validation)return; try{await onSubmit({magnetUri:magnetUri.trim(),destination:destination.trim()}); magnetUri='';}catch{}}
  async function choose(){const path=await onChooseFolder(); if(path)destination=path}
</script>

{#if open}
  <div class="backdrop" role="presentation" onclick={(event)=>{if(event.target===event.currentTarget)onClose()}}>
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="magnet-title">
      <header><span><Icon name="magnet" size={19} /></span><div><p>New download</p><h2 id="magnet-title">Add a magnet link</h2></div><button type="button" aria-label="Close" disabled={busy} onclick={onClose}><Icon name="x" size={16}/></button></header>
      <form onsubmit={submit}><label>Magnet URI<textarea rows="4" bind:value={magnetUri} placeholder="magnet:?xt=urn:btih:…" spellcheck="false"></textarea></label><label>Download folder<div class="folder-field"><input bind:value={destination} /><button type="button" onclick={choose}>Browse</button></div></label>{#if validation}<p class="validation">{validation}</p>{/if}<footer><button type="button" disabled={busy} onclick={onClose}>Cancel</button><button class="confirm" type="submit" disabled={busy}>{busy?'Adding…':'Add magnet'}</button></footer></form>
    </div>
  </div>
{/if}

<style>
  .backdrop{position:fixed;z-index:100;inset:0;display:grid;place-items:center;padding:20px;background:var(--backdrop)}.modal{width:min(520px,100%);overflow:hidden;border:1px solid var(--border-strong);border-radius:var(--radius-xl);background:var(--surface-overlay);box-shadow:var(--shadow-modal);animation:modal-in .18s ease}.modal header{display:grid;grid-template-columns:42px 1fr auto;align-items:center;gap:11px;padding:18px 20px;border-bottom:1px solid var(--border-subtle)}.modal header>span{width:38px;height:38px;display:grid;place-items:center;border:1px solid var(--cyan-border);border-radius:11px;background:var(--cyan-soft);color:var(--cyan-text)}header p{margin:0;color:var(--text-faint);font-size:9px;text-transform:uppercase;letter-spacing:.1em}h2{margin:2px 0 0;color:var(--text-strong);font-size:16px}header button{width:31px;height:31px;display:grid;place-items:center;border:0;border-radius:9px;background:transparent;color:var(--text-muted)}form{padding:18px 20px 20px}label{display:grid;gap:6px;margin-bottom:15px;color:var(--text-muted);font-size:10px;font-weight:650}textarea,input{width:100%;padding:10px 11px;border:1px solid var(--border-default);border-radius:var(--radius-md);outline:0;background:var(--surface-input);color:var(--text-strong);font-size:11px;resize:vertical}textarea:focus,input:focus{border-color:var(--focus-border);box-shadow:0 0 0 3px var(--focus-ring)}.folder-field{display:grid;grid-template-columns:1fr auto;gap:7px}.folder-field button,footer button{padding:0 12px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-default);font-size:10px;font-weight:650}.validation{margin:-5px 0 12px;color:var(--danger);font-size:10px}footer{display:flex;justify-content:flex-end;gap:8px;margin-top:7px}footer button{height:36px}.confirm{min-width:112px;border-color:transparent!important;background:var(--accent)!important;color:#fff!important}@keyframes modal-in{from{opacity:0;transform:translateY(8px) scale(.985)}}
</style>
