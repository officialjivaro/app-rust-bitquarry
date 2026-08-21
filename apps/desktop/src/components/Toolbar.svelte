<script lang="ts">
  import type { Theme } from '../bridge';
  import Icon from './Icon.svelte';

  interface Props {
    searchQuery: string;
    theme: Theme;
    addTorrentBusy: boolean;
    onSearch: (query: string) => void;
    onAddTorrent: () => void;
    onAddMagnet: () => void;
    onToggleTheme: () => void;
    onOpenSettings: () => void;
    onOpenHelp: () => void;
  }
  let { searchQuery, theme, addTorrentBusy, onSearch, onAddTorrent, onAddMagnet, onToggleTheme, onOpenSettings, onOpenHelp }: Props = $props();
</script>

<header class="toolbar">
  <div class="heading"><p>Download queue</p><h1>Your torrents</h1></div>
  <div class="toolbar-actions">
    <label class="search-field">
      <Icon name="search" size={15} />
      <span class="sr-only">Search downloads</span>
      <input value={searchQuery} oninput={(event) => onSearch(event.currentTarget.value)} placeholder="Search" />
    </label>
    <button class="button secondary" type="button" onclick={onAddMagnet}><Icon name="magnet" size={16} /><span>Magnet</span></button>
    <button class="button primary" type="button" disabled={addTorrentBusy} onclick={onAddTorrent}><Icon name="file-plus" size={16} /><span>{addTorrentBusy ? 'Opening…' : 'Add torrent'}</span></button>
    <button class="theme-button" type="button" aria-label="Open settings" onclick={onOpenSettings}><Icon name="settings" size={17} /></button>
    <button class="theme-button" type="button" aria-label="Help and links" onclick={onOpenHelp}><Icon name="help" size={17} /></button>
    <button class="theme-button" type="button" aria-label={`Use ${theme === 'dark' ? 'light' : 'dark'} theme`} onclick={onToggleTheme}><Icon name={theme === 'dark' ? 'sun' : 'moon'} size={17} /></button>
  </div>
</header>

<style>
  .toolbar{display:flex;align-items:flex-end;justify-content:space-between;gap:24px;padding:25px 26px 18px}.heading p{margin:0 0 2px;color:var(--accent-text);font-size:10px;font-weight:720;letter-spacing:.13em;text-transform:uppercase}.heading h1{margin:0;color:var(--text-strong);font-size:clamp(22px,2vw,28px);font-weight:680;letter-spacing:-.035em;line-height:1.15}.toolbar-actions{display:flex;align-items:center;gap:8px}.search-field{width:clamp(150px,17vw,220px);height:38px;display:flex;align-items:center;gap:8px;padding:0 11px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-input);color:var(--text-faint)}.search-field:focus-within{color:var(--accent-text);border-color:var(--focus-border);background:var(--surface-raised);box-shadow:0 0 0 3px var(--focus-ring)}.search-field input{width:100%;min-width:0;border:0;outline:0;background:transparent;color:var(--text-strong);font-size:12px}.button{height:38px;padding:0 13px;display:inline-flex;align-items:center;justify-content:center;gap:7px;border:1px solid transparent;border-radius:var(--radius-md);font-size:12px;font-weight:650;white-space:nowrap}.button.primary{color:#fff;background:var(--accent);box-shadow:0 7px 18px var(--accent-shadow)}.button.primary:hover{background:var(--accent-hover)}.button.secondary{color:var(--text-default);border-color:var(--border-default);background:var(--surface-raised)}.button.secondary:hover,.theme-button:hover{color:var(--text-strong);border-color:var(--border-strong);background:var(--surface-hover)}.theme-button{width:38px;height:38px;display:grid;place-items:center;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-muted)}
  @media(max-width:1050px){.toolbar{align-items:stretch;padding:17px 16px 13px}.heading{display:none}.toolbar-actions{width:100%}.search-field{flex:1;width:auto}.button span{display:none}.button{width:38px;padding:0}}
</style>
