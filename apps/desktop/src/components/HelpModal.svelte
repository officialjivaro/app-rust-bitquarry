<script lang="ts">
  import type { ExternalAction } from '../bridge';
  import Icon from './Icon.svelte';

  interface Props {
    open: boolean;
    onClose: () => void;
    onOpenAction: (action: ExternalAction) => void;
  }

  let { open, onClose, onOpenAction }: Props = $props();

  const links: Array<{ action: ExternalAction; title: string; description: string }> = [
    { action: 'jtorrent', title: 'Search with Jtorrent', description: 'Find public torrent listings on jtorrent.net.' },
    { action: 'downloads', title: 'BitQuarry downloads', description: 'Open the official download hub.' },
    { action: 'donate', title: 'Donate', description: 'Support continued development.' },
    { action: 'proxies', title: 'Proxy resources', description: 'Browse the proxy hub.' },
    { action: 'vpn', title: 'VPN resources', description: 'Browse the VPN hub.' }
  ];
</script>

{#if open}
  <div class="backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) onClose(); }}>
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="help-title">
      <header>
        <span><Icon name="help" size={19} /></span>
        <div><p>BitQuarry</p><h2 id="help-title">Help and links</h2></div>
        <button type="button" aria-label="Close" onclick={onClose}><Icon name="x" size={16} /></button>
      </header>
      <div class="content">
        <p class="intro">These approved pages open in your system browser. BitQuarry never navigates its app window to external content.</p>
        <div class="links">
          {#each links as link}
            <button type="button" onclick={() => onOpenAction(link.action)}>
              <span>{link.title}</span>
              <small>{link.description}</small>
              <span class="link-icon"><Icon name="chevron-right" size={16} /></span>
            </button>
          {/each}
        </div>
      </div>
      <footer><span>BitQuarry v0.4</span><button type="button" onclick={onClose}>Done</button></footer>
    </div>
  </div>
{/if}

<style>
  .backdrop{position:fixed;z-index:115;inset:0;display:grid;place-items:center;padding:18px;background:var(--backdrop)}.modal{width:min(500px,100%);overflow:hidden;border:1px solid var(--border-strong);border-radius:var(--radius-xl);background:var(--surface-overlay);box-shadow:var(--shadow-modal)}header{display:grid;grid-template-columns:42px 1fr auto;align-items:center;gap:11px;padding:17px 20px;border-bottom:1px solid var(--border-subtle)}header>span{width:38px;height:38px;display:grid;place-items:center;border:1px solid var(--accent-border);border-radius:11px;background:var(--accent-soft);color:var(--accent-text)}header p{margin:0;color:var(--text-faint);font-size:9px;text-transform:uppercase;letter-spacing:.1em}h2{margin:2px 0 0;color:var(--text-strong);font-size:16px}header button{width:31px;height:31px;display:grid;place-items:center;border:0;background:transparent;color:var(--text-muted)}.content{padding:18px 20px}.intro{margin:0 0 14px;color:var(--text-muted);font-size:10.5px;line-height:1.55}.links{display:grid;gap:7px}.links button{min-height:54px;display:grid;grid-template-columns:1fr auto;grid-template-rows:auto auto;align-items:center;gap:2px 10px;padding:10px 12px;text-align:left;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-strong)}.links button:hover{border-color:var(--border-strong);background:var(--surface-hover)}.links span{font-size:11px;font-weight:680}.links small{color:var(--text-faint);font-size:9.5px}.links .link-icon{grid-column:2;grid-row:1/3;color:var(--text-muted)}footer{display:flex;justify-content:space-between;align-items:center;padding:13px 20px;border-top:1px solid var(--border-subtle);color:var(--text-faint);font-size:9px}footer button{height:34px;padding:0 14px;border:1px solid transparent;border-radius:var(--radius-md);background:var(--accent);color:#fff;font-size:10px;font-weight:650}
</style>
