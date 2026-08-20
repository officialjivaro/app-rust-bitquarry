<script lang="ts">
  import type { PreviewPageState } from '../app/app-state.svelte';
  import type { AddPreview, AddPreviewInput, FileSelection, SeedingPolicy, TorrentFile } from '../bridge';
  import { formatBytes } from '../lib/format';
  import Icon from './Icon.svelte';

  interface Props {
    preview: AddPreview | null;
    page: PreviewPageState | null;
    defaultDestination: string;
    busy: boolean;
    onClose: () => void;
    onSubmit: (input: Omit<AddPreviewInput, 'token'>) => Promise<void>;
    onChooseFolder: () => Promise<string | null>;
    onLoadPage: (offset: number) => void;
  }

  let { preview, page, defaultDestination, busy, onClose, onSubmit, onChooseFolder, onLoadPage }: Props = $props();
  let destination = $state('');
  let selectionMode = $state<'all-except' | 'only'>('all-except');
  let changedIndices = $state<number[]>([]);
  let startPaused = $state(false);
  let downloadLimit = $state('');
  let uploadLimit = $state('');
  let seedingMode = $state<'inherit' | 'disabled' | 'unlimited' | 'ratio' | 'time'>('inherit');
  let seedRatio = $state('2');
  let seedMinutes = $state('60');
  let validation = $state('');
  let lastToken = '';

  $effect(() => {
    if (preview && preview.token !== lastToken) {
      lastToken = preview.token;
      destination = defaultDestination;
      selectionMode = 'all-except';
      changedIndices = [];
      startPaused = false;
      downloadLimit = '';
      uploadLimit = '';
      seedingMode = 'inherit';
      validation = '';
    }
  });

  function isChecked(file: TorrentFile) {
    if (!file.selected) return false;
    return selectionMode === 'all-except'
      ? !changedIndices.includes(file.index)
      : changedIndices.includes(file.index);
  }

  function toggleFile(file: TorrentFile) {
    if (!file.selected) return;
    changedIndices = changedIndices.includes(file.index)
      ? changedIndices.filter((index) => index !== file.index)
      : [...changedIndices, file.index];
  }

  function selectAll() {
    selectionMode = 'all-except';
    changedIndices = [];
  }

  function selectNone() {
    selectionMode = 'only';
    changedIndices = [];
  }

  function parseLimit(value: string, label: string): number | null {
    if (!value.trim()) return null;
    const parsed = Number(value);
    if (!Number.isInteger(parsed) || parsed < 1 || parsed > 34_000_000) {
      throw new Error(`${label} must be between 1 and 34,000,000 kbps.`);
    }
    return parsed;
  }

  function policy(): SeedingPolicy | null {
    if (seedingMode === 'inherit') return null;
    if (seedingMode === 'disabled' || seedingMode === 'unlimited') return { mode: seedingMode };
    if (seedingMode === 'ratio') {
      const ratio = Number(seedRatio);
      if (!Number.isFinite(ratio) || ratio < 0.1 || ratio > 1000) throw new Error('Seed ratio must be between 0.1 and 1000.');
      return { mode: 'ratio', ratio };
    }
    const minutes = Number(seedMinutes);
    if (!Number.isInteger(minutes) || minutes < 1 || minutes > 525_600) throw new Error('Seed time must be between 1 and 525,600 minutes.');
    return { mode: 'time', minutes };
  }

  async function chooseFolder() {
    const path = await onChooseFolder();
    if (path) destination = path;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    validation = '';
    try {
      if (!destination.trim()) throw new Error('Choose a download folder.');
      if (selectionMode === 'only' && changedIndices.length === 0) throw new Error('Select at least one file.');
      const selection: FileSelection = selectionMode === 'all-except'
        ? { mode: 'all-except', except: changedIndices }
        : { mode: 'only', include: changedIndices };
      await onSubmit({
        destination: destination.trim(),
        selection,
        startPaused,
        downloadLimitKbps: parseLimit(downloadLimit, 'Download limit'),
        uploadLimitKbps: parseLimit(uploadLimit, 'Upload limit'),
        seedingPolicy: policy()
      });
    } catch (error) {
      validation = error instanceof Error ? error.message : 'Could not add this torrent.';
    }
  }
</script>

{#if preview}
  <div class="backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) onClose(); }}>
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="preview-title">
      <header>
        <span><Icon name={preview.source === 'magnet' ? 'magnet' : 'file'} size={19} /></span>
        <div><p>Ready to add</p><h2 id="preview-title" title={preview.name}>{preview.name}</h2></div>
        <button type="button" aria-label="Close" disabled={busy} onclick={onClose}><Icon name="x" size={16} /></button>
      </header>
      <form onsubmit={submit}>
        <div class="summary"><strong>{formatBytes(preview.totalBytes)}</strong><span>{preview.fileCount} file{preview.fileCount === 1 ? '' : 's'} · {preview.infoHash.slice(0, 12)}…</span></div>
        {#if preview.trackers.length}<div class="trackers"><strong>Trackers</strong><span title={preview.trackers.join('\n')}>{preview.trackers.join(' · ')}</span></div>{/if}
        <label>Download folder<div class="folder-field"><input bind:value={destination} /><button type="button" onclick={chooseFolder}>Browse</button></div></label>
        <section class="files">
          <div class="section-heading"><div><strong>Files</strong><span>Select before downloading</span></div><div><button type="button" onclick={selectAll}>All</button><button type="button" onclick={selectNone}>None</button></div></div>
          {#if page?.loading}<p class="muted">Loading file list…</p>{:else if page?.error}<p class="validation">{page.error}</p>{:else}<ul>{#each page?.files ?? preview.files as file (file.index)}<li><label class:disabled={!file.selected}><input type="checkbox" checked={isChecked(file)} disabled={!file.selected} onchange={() => toggleFile(file)} /><span title={file.path}>{file.path}</span><small>{formatBytes(file.sizeBytes)}</small></label></li>{/each}</ul>{/if}
          {#if page && page.total > page.limit}<div class="pagination"><button type="button" disabled={page.offset === 0} onclick={() => onLoadPage(Math.max(0, page.offset - page.limit))}>Previous</button><span>{page.offset + 1}–{Math.min(page.total, page.offset + page.files.length)} of {page.total}</span><button type="button" disabled={page.offset + page.limit >= page.total} onclick={() => onLoadPage(page.offset + page.limit)}>Next</button></div>{/if}
        </section>
        <details>
          <summary>Per-torrent options</summary>
          <div class="option-grid"><label>Download limit (kbps)<input type="number" min="1" placeholder="Inherit" bind:value={downloadLimit} /></label><label>Upload limit (kbps)<input type="number" min="1" placeholder="Inherit" bind:value={uploadLimit} /></label></div>
          <label>Seeding<select bind:value={seedingMode}><option value="inherit">Use global setting</option><option value="unlimited">Indefinitely</option><option value="disabled">Do not seed</option><option value="ratio">Until ratio</option><option value="time">For a time</option></select></label>
          {#if seedingMode === 'ratio'}<label>Ratio target<input type="number" min="0.1" step="0.1" bind:value={seedRatio} /></label>{:else if seedingMode === 'time'}<label>Seed minutes<input type="number" min="1" bind:value={seedMinutes} /></label>{/if}
          <label class="check"><input type="checkbox" bind:checked={startPaused} /> Add paused</label>
        </details>
        {#if validation}<p class="validation">{validation}</p>{/if}
        <footer><button type="button" disabled={busy} onclick={onClose}>Cancel</button><button class="confirm" type="submit" disabled={busy}>{busy ? 'Adding…' : 'Add torrent'}</button></footer>
      </form>
    </div>
  </div>
{/if}

<style>
  .backdrop{position:fixed;z-index:105;inset:0;display:grid;place-items:center;padding:18px;background:var(--backdrop)}.modal{width:min(720px,100%);max-height:min(780px,calc(100dvh - 36px));display:flex;flex-direction:column;overflow:hidden;border:1px solid var(--border-strong);border-radius:var(--radius-xl);background:var(--surface-overlay);box-shadow:var(--shadow-modal)}header{display:grid;grid-template-columns:42px 1fr auto;align-items:center;gap:11px;padding:17px 20px;border-bottom:1px solid var(--border-subtle)}header>span{width:38px;height:38px;display:grid;place-items:center;border:1px solid var(--accent-border);border-radius:11px;background:var(--accent-soft);color:var(--accent-text)}header p{margin:0;color:var(--text-faint);font-size:9px;text-transform:uppercase;letter-spacing:.1em}h2{max-width:560px;margin:2px 0 0;overflow:hidden;color:var(--text-strong);font-size:16px;text-overflow:ellipsis;white-space:nowrap}header button{width:31px;height:31px;display:grid;place-items:center;border:0;border-radius:9px;background:transparent;color:var(--text-muted)}form{min-height:0;padding:17px 20px 20px;overflow:auto}.summary{display:flex;align-items:baseline;gap:10px;margin-bottom:14px}.summary strong{font-size:18px;color:var(--text-strong)}.summary span{font-size:10px;color:var(--text-faint)}form>label,details label{display:grid;gap:6px;margin-bottom:13px;color:var(--text-muted);font-size:10px;font-weight:650}input,select{width:100%;height:36px;padding:0 10px;border:1px solid var(--border-default);border-radius:var(--radius-md);outline:0;background:var(--surface-input);color:var(--text-strong);font-size:10.5px}.folder-field{display:grid;grid-template-columns:1fr auto;gap:7px}.folder-field button,footer button,.section-heading button,.pagination button{padding:0 12px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-default);font-size:10px;font-weight:650}.files{overflow:hidden;border:1px solid var(--border-subtle);border-radius:var(--radius-md);background:var(--surface-card)}.section-heading{display:flex;align-items:center;justify-content:space-between;padding:10px 12px;border-bottom:1px solid var(--border-subtle)}.section-heading>div:first-child{display:grid}.section-heading strong{font-size:11px}.section-heading span{font-size:9px;color:var(--text-faint)}.section-heading button{height:27px;padding:0 8px;margin-left:5px}.files ul{max-height:235px;margin:0;padding:0;overflow:auto;list-style:none}.files li label{display:grid;grid-template-columns:auto minmax(0,1fr) auto;align-items:center;gap:8px;padding:8px 11px;border-bottom:1px solid var(--border-subtle);font-size:9.5px}.files li label.disabled{opacity:.45}.files li input{width:14px;height:14px}.files li span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.files li small{color:var(--text-faint)}.pagination{display:flex;align-items:center;justify-content:space-between;padding:8px 10px}.pagination button{height:27px}.pagination span{font-size:9px;color:var(--text-faint)}details{margin-top:13px;padding:10px 12px;border:1px solid var(--border-subtle);border-radius:var(--radius-md)}summary{cursor:pointer;color:var(--text-muted);font-size:10px;font-weight:650}.option-grid{display:grid;grid-template-columns:1fr 1fr;gap:10px;margin-top:12px}.check{display:flex!important;grid-template-columns:auto 1fr!important;align-items:center}.check input{width:14px;height:14px}.validation,.muted{margin:10px 0;color:var(--danger);font-size:10px}.muted{padding:14px;color:var(--text-faint)}footer{display:flex;justify-content:flex-end;gap:8px;margin-top:15px}footer button{height:36px}.confirm{min-width:112px;border-color:transparent!important;background:var(--accent)!important;color:#fff!important}@media(max-width:600px){.option-grid{grid-template-columns:1fr}.modal{max-height:calc(100dvh - 18px)}h2{max-width:65vw}}
  .summary:has(+.trackers){margin-bottom:8px}.trackers{display:flex;min-width:0;gap:7px;margin-bottom:14px;color:var(--text-faint);font-size:9px}.trackers strong{flex:none;color:var(--text-muted)}.trackers span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
</style>
