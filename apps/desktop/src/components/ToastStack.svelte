<script lang="ts">
  import type { Toast } from '../app/app-state.svelte';
  import Icon from './Icon.svelte';
  interface Props { toasts:Toast[]; onDismiss:(id:number)=>void }
  let { toasts,onDismiss }:Props=$props();
</script>
<div class="toast-region" aria-live="polite" aria-label="Notifications">{#each toasts as toast (toast.id)}<article class={toast.tone}><span><Icon name={toast.tone==='success'?'check':toast.tone==='error'?'alert':'all'} size={15}/></span><div><strong>{toast.title}</strong>{#if toast.message}<p>{toast.message}</p>{/if}</div><button type="button" aria-label="Dismiss notification" onclick={()=>onDismiss(toast.id)}><Icon name="x" size={14}/></button></article>{/each}</div>
<style>
  .toast-region{position:fixed;z-index:110;right:18px;bottom:48px;width:min(360px,calc(100vw - 28px));display:grid;gap:8px}article{display:grid;grid-template-columns:28px 1fr 27px;align-items:start;gap:8px;padding:11px;border:1px solid var(--border-strong);border-radius:var(--radius-md);background:var(--surface-overlay);box-shadow:var(--shadow-toast);animation:toast-in .18s ease}article>span{width:27px;height:27px;display:grid;place-items:center;border-radius:8px;background:var(--accent-soft);color:var(--accent-text)}article.success>span{background:var(--success-soft);color:var(--success)}article.error>span{background:var(--danger-soft);color:var(--danger)}strong{display:block;color:var(--text-strong);font-size:10.5px}p{margin:3px 0 0;color:var(--text-faint);font-size:9.5px;line-height:1.4}button{width:27px;height:27px;display:grid;place-items:center;border:0;border-radius:8px;background:transparent;color:var(--text-faint)}button:hover{background:var(--surface-hover);color:var(--text-strong)}@keyframes toast-in{from{opacity:0;transform:translateY(8px)}}
</style>
