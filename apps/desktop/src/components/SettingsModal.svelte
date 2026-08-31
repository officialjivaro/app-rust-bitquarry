<script lang="ts">
  import type { AppSettings, CloseBehavior, NetworkSettings, NetworkStatus, ProtocolEncryptionMode, SeedingMode, Theme } from '../bridge';
  import Icon from './Icon.svelte';

  interface Props {
    open: boolean;
    settings: AppSettings;
    networkStatus: NetworkStatus;
    busy: boolean;
    proxyCredentialBusy: boolean;
    onClose: () => void;
    onSave: (settings: AppSettings) => Promise<void>;
    onChooseFolder: () => Promise<string | null>;
    onManageProxyPassword: () => void;
    onClearProxyPassword: () => void;
    updateCheckBusy: boolean;
    onCheckForUpdates: () => void;
  }
  let { open, settings, networkStatus, busy, proxyCredentialBusy, onClose, onSave, onChooseFolder, onManageProxyPassword, onClearProxyPassword, updateCheckBusy, onCheckForUpdates }: Props = $props();
  let defaultPath = $state('');
  let downloadLimit = $state('');
  let uploadLimit = $state('100');
  let maxDownloads = $state('3');
  let maxSeeds = $state('5');
  let seedingMode = $state<SeedingMode>('unlimited');
  let ratioLimit = $state('2');
  let timeLimit = $state('60');
  let theme = $state<Theme>('dark');
  let closeBehavior = $state<CloseBehavior>('tray');
  let startWithWindows = $state(false);
  let startMinimized = $state(true);
  let notificationsEnabled = $state(true);
  let hideTorrentNames = $state(false);
  let automaticUpdateChecks = $state(true);
  let protocolEncryption = $state<ProtocolEncryptionMode>('prefer');
  let incomingConnections = $state(true);
  let listenPort = $state('49152');
  let dht = $state(true);
  let pex = $state(true);
  let lsd = $state(false);
  let upnp = $state(false);
  let natPmp = $state(false);
  let peerLimitPerTorrent = $state('80');
  let peerLimitTotal = $state('200');
  let proxyEnabled = $state(false);
  let proxyStrict = $state(true);
  let proxyHost = $state('');
  let proxyPort = $state('1080');
  let proxyUsername = $state('');
  let blocklistEnabled = $state(false);
  let blocklistSource = $state('');
  let validation = $state('');
  let opened = false;

  $effect(() => {
    if (open && !opened) {
      opened = true;
      defaultPath = settings.downloads.defaultPath;
      downloadLimit = settings.bandwidth.downloadLimitKbps?.toString() ?? '';
      uploadLimit = settings.bandwidth.uploadLimitKbps?.toString() ?? '';
      maxDownloads = settings.queue.maxActiveDownloads.toString();
      maxSeeds = settings.queue.maxActiveSeeds.toString();
      seedingMode = settings.seeding.mode;
      ratioLimit = settings.seeding.ratioLimit.toString();
      timeLimit = settings.seeding.timeLimitMinutes.toString();
      theme = settings.appearance.theme;
      closeBehavior = settings.desktop.closeBehavior;
      startWithWindows = settings.desktop.startWithWindows;
      startMinimized = settings.desktop.startMinimized;
      notificationsEnabled = settings.notifications.enabled;
      hideTorrentNames = settings.notifications.hideTorrentNames;
      automaticUpdateChecks = settings.updates.automaticChecks;
      protocolEncryption = settings.network.protocolEncryption;
      incomingConnections = settings.network.incomingConnections;
      listenPort = settings.network.listenPort.toString();
      dht = settings.network.dht;
      pex = settings.network.pex;
      lsd = settings.network.lsd;
      upnp = settings.network.upnp;
      natPmp = settings.network.natPmp;
      peerLimitPerTorrent = settings.network.peerLimitPerTorrent.toString();
      peerLimitTotal = settings.network.peerLimitTotal.toString();
      proxyEnabled = settings.network.proxy.enabled;
      proxyStrict = settings.network.proxy.strict;
      proxyHost = settings.network.proxy.host;
      proxyPort = settings.network.proxy.port.toString();
      proxyUsername = settings.network.proxy.username;
      blocklistEnabled = settings.network.blocklist.enabled;
      blocklistSource = settings.network.blocklist.source;
      validation = '';
    } else if (!open) {
      opened = false;
    }
  });

  function optionalRate(value: string, label: string) {
    if (!value.trim()) return null;
    const parsed = Number(value);
    if (!Number.isInteger(parsed) || parsed < 1 || parsed > 34_000_000) throw new Error(`${label} must be between 1 and 34,000,000 kbps.`);
    return parsed;
  }

  function integer(value: string, label: string, maximum: number) {
    const parsed = Number(value);
    if (!Number.isInteger(parsed) || parsed < 1 || parsed > maximum) throw new Error(`${label} must be between 1 and ${maximum}.`);
    return parsed;
  }

  async function chooseFolder() {
    const path = await onChooseFolder();
    if (path) defaultPath = path;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    validation = '';
    try {
      if (!defaultPath.trim()) throw new Error('Choose a default download folder.');
      const ratio = Number(ratioLimit);
      if (!Number.isFinite(ratio) || ratio < 0.1 || ratio > 1000) throw new Error('Seed ratio must be between 0.1 and 1000.');
      const network: NetworkSettings = {
        protocolEncryption,
        incomingConnections,
        listenPort: integer(listenPort, 'Listen port', 65535),
        dht,
        pex,
        lsd,
        upnp,
        natPmp,
        peerLimitPerTorrent: integer(peerLimitPerTorrent, 'Peers per torrent', 5000),
        peerLimitTotal: integer(peerLimitTotal, 'Total peers', 5000),
        proxy: {
          enabled: proxyEnabled,
          strict: proxyStrict,
          host: proxyHost.trim(),
          port: integer(proxyPort, 'Proxy port', 65535),
          username: proxyUsername
        },
        blocklist: { enabled: blocklistEnabled, source: blocklistSource.trim() }
      };
      if (network.listenPort < 1024) throw new Error('Listen port must be between 1024 and 65,535.');
      if (network.peerLimitTotal < network.peerLimitPerTorrent) throw new Error('Total peers cannot be lower than peers per torrent.');
      if (proxyEnabled && !network.proxy.host) throw new Error('Enter a SOCKS5 proxy host.');
      if (blocklistEnabled && !network.blocklist.source) throw new Error('Enter a local blocklist path or HTTPS URL.');
      if (proxyEnabled && !proxyStrict && !window.confirm('Strict privacy mode is off. DHT, LSD, UDP trackers, incoming connections, port mapping, and update checks may use direct networking. Peer TCP and HTTP(S) trackers will still use the proxy without direct fallback. Continue?')) return;
      if (JSON.stringify(network) !== JSON.stringify(settings.network) && !window.confirm('Network changes take effect after BitQuarry restarts. Save these changes?')) return;
      await onSave({
        version: settings.version,
        downloads: { defaultPath: defaultPath.trim() },
        bandwidth: {
          downloadLimitKbps: optionalRate(downloadLimit, 'Download limit'),
          uploadLimitKbps: optionalRate(uploadLimit, 'Upload limit')
        },
        queue: {
          maxActiveDownloads: integer(maxDownloads, 'Active downloads', 1000),
          maxActiveSeeds: integer(maxSeeds, 'Active seeds', 1000)
        },
        seeding: {
          mode: seedingMode,
          ratioLimit: ratio,
          timeLimitMinutes: integer(timeLimit, 'Seed time', 525_600)
        },
        appearance: { theme },
        desktop: { closeBehavior, startWithWindows, startMinimized },
        notifications: { enabled: notificationsEnabled, hideTorrentNames },
        updates: { automaticChecks: automaticUpdateChecks },
        network
      });
    } catch (error) {
      validation = error instanceof Error ? error.message : 'Could not save settings.';
    }
  }
</script>

{#if open}
  <div class="backdrop" role="presentation" onclick={(event) => { if (event.target === event.currentTarget) onClose(); }}>
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="settings-title">
      <header><span><Icon name="settings" size={19} /></span><div><p>BitQuarry</p><h2 id="settings-title">Settings</h2></div><button type="button" aria-label="Close" disabled={busy} onclick={onClose}><Icon name="x" size={16}/></button></header>
      <form onsubmit={submit}>
        <section><h3>Downloads</h3><label>Default folder<div class="folder-field"><input bind:value={defaultPath} /><button type="button" onclick={chooseFolder}>Browse</button></div></label></section>
        <section><h3>Bandwidth</h3><p>Decimal kbps. Leave download blank for unlimited.</p><div class="grid"><label>Download limit<input type="number" min="1" placeholder="Unlimited" bind:value={downloadLimit} /></label><label>Upload limit<input type="number" min="1" placeholder="Unlimited" bind:value={uploadLimit} /></label></div></section>
        <section><h3>Queue</h3><div class="grid"><label>Active downloads<input type="number" min="1" max="1000" bind:value={maxDownloads} /></label><label>Active seeds<input type="number" min="1" max="1000" bind:value={maxSeeds} /></label></div></section>
        <section><h3>Seeding</h3><label>Default policy<select bind:value={seedingMode}><option value="unlimited">Seed indefinitely</option><option value="disabled">Do not seed</option><option value="ratio">Stop at ratio</option><option value="time">Stop after time</option></select></label>{#if seedingMode === 'ratio'}<label>Ratio target<input type="number" min="0.1" step="0.1" bind:value={ratioLimit} /></label>{:else if seedingMode === 'time'}<label>Minutes<input type="number" min="1" bind:value={timeLimit} /></label>{/if}</section>
        <section>
          <div class="section-heading"><div><h3>Network</h3><p>Changes apply after restart.</p></div>{#if networkStatus.restartRequired}<span class="restart-badge">Restart required</span>{/if}</div>
          <label class="encryption-setting">Peer protocol encryption<select bind:value={protocolEncryption}><option value="disabled">Disabled</option><option value="prefer">Prefer encrypted (recommended)</option><option value="require">Require encrypted</option></select></label>
          <p class="policy-note">MSE/PE disguises peer traffic. It does not provide anonymity, confidentiality, or replace a VPN. Require mode rejects peers that only support plaintext.</p>
          <div class="grid"><label>Listen port<input type="number" min="1024" max="65535" bind:value={listenPort} /></label><label>Peers per torrent<input type="number" min="1" max="5000" bind:value={peerLimitPerTorrent} /></label><label>Total peers<input type="number" min="1" max="5000" bind:value={peerLimitTotal} /></label></div>
          <div class="toggle-grid">
            <label class="toggle"><input type="checkbox" bind:checked={incomingConnections} /><span>Incoming connections</span></label>
            <label class="toggle"><input type="checkbox" bind:checked={dht} /><span>DHT discovery</span></label>
            <label class="toggle"><input type="checkbox" bind:checked={pex} /><span>Peer exchange (PEX)</span></label>
            <label class="toggle"><input type="checkbox" bind:checked={lsd} /><span>Local peer discovery (LSD)</span></label>
            <label class="toggle"><input type="checkbox" bind:checked={upnp} disabled={!incomingConnections} /><span>UPnP port mapping</span></label>
            <label class="toggle"><input type="checkbox" bind:checked={natPmp} disabled={!incomingConnections} /><span>NAT-PMP port mapping</span></label>
          </div>
          <div class="runtime-status">
            <span>Listening: {networkStatus.incomingConnectionsActive ? `TCP/uTP ${networkStatus.listenPort}` : 'off'}</span>
            <span>DHT: {networkStatus.dhtActive ? 'on' : 'off'}</span>
            <span>PEX: {networkStatus.pexActive ? 'on' : 'off'}</span>
            <span>LSD: {networkStatus.lsdActive ? 'on' : 'off'}</span>
            <span>UDP trackers: {networkStatus.udpTrackersActive ? 'on' : 'off'}</span>
          </div>
        </section>
        <section>
          <h3>SOCKS5 proxy</h3><p>Strict mode prevents direct fallback and disables discovery paths that cannot use the proxy.</p>
          <label class="toggle"><input type="checkbox" bind:checked={proxyEnabled} /><span>Use proxy for peers and HTTP(S) trackers</span></label>
          <label class="toggle"><input type="checkbox" bind:checked={proxyStrict} disabled={!proxyEnabled} /><span>Strict privacy mode</span></label>
          <div class="grid proxy-fields"><label>Host<input autocomplete="off" placeholder="127.0.0.1" bind:value={proxyHost} disabled={!proxyEnabled} /></label><label>Port<input type="number" min="1" max="65535" bind:value={proxyPort} disabled={!proxyEnabled} /></label><label>Username<input autocomplete="off" bind:value={proxyUsername} disabled={!proxyEnabled} /></label></div>
          <div class="credential-row"><div><strong>Password</strong><span>{networkStatus.proxyPasswordSaved ? 'Saved in Windows Credential Manager' : 'No saved password'}</span></div><button type="button" disabled={proxyCredentialBusy} onclick={onManageProxyPassword}>{proxyCredentialBusy ? 'Opening…' : 'Manage password'}</button>{#if networkStatus.proxyPasswordSaved}<button type="button" disabled={proxyCredentialBusy} onclick={onClearProxyPassword}>Clear</button>{/if}</div>
          <p class:status-error={networkStatus.proxy.state === 'authentication-failed' || networkStatus.proxy.state === 'unreachable'} class="status-line">{networkStatus.proxy.message || 'Proxy health monitoring is disabled.'}</p>
          {#if networkStatus.strictProxyActive}<p class="policy-note">Strict proxy is active. Incoming connections, DHT, LSD, UDP trackers, UPnP, NAT-PMP, and direct updater fallback are off.</p>{/if}
        </section>
        <section>
          <h3>IP blocklist</h3><p>Use an absolute local path or credential-free HTTPS URL. The last valid copy is kept locally.</p>
          <label class="toggle"><input type="checkbox" bind:checked={blocklistEnabled} /><span>Enable blocklist</span></label>
          <label>Source<input placeholder="C:\blocklists\ipfilter.dat or https://…" bind:value={blocklistSource} disabled={!blocklistEnabled} /></label>
          <p class:status-error={networkStatus.blocklist.state === 'error'} class="status-line">{networkStatus.blocklist.message || 'Blocklist is disabled.'}{networkStatus.blocklist.entries ? ` ${networkStatus.blocklist.entries.toLocaleString()} entries.` : ''}</p>
          <div class="runtime-status"><span>UPnP: {networkStatus.portMapping.upnp.state}</span><span>NAT-PMP: {networkStatus.portMapping.natPmp.state}</span></div>
        </section>
        <section><h3>Appearance</h3><label>Theme<select bind:value={theme}><option value="dark">Dark</option><option value="light">Light</option></select></label></section>
        <section><h3>Desktop</h3><label>Close button<select bind:value={closeBehavior}><option value="tray">Keep running in the tray</option><option value="quit">Quit BitQuarry</option></select></label><label class="toggle"><input type="checkbox" bind:checked={startWithWindows} /><span>Start BitQuarry with Windows</span></label><label class="toggle"><input type="checkbox" bind:checked={startMinimized} disabled={!startWithWindows} /><span>Start hidden in the tray</span></label></section>
        <section><h3>Notifications</h3><label class="toggle"><input type="checkbox" bind:checked={notificationsEnabled} /><span>Show native desktop notifications</span></label><label class="toggle"><input type="checkbox" bind:checked={hideTorrentNames} disabled={!notificationsEnabled} /><span>Hide torrent names in notifications</span></label></section>
        <section><h3>Updates</h3><label class="toggle"><input type="checkbox" bind:checked={automaticUpdateChecks} /><span>Check automatically when BitQuarry starts</span></label><button class="check-update" type="button" disabled={updateCheckBusy} onclick={onCheckForUpdates}>{updateCheckBusy ? 'Checking…' : 'Check for updates'}</button></section>
        {#if validation}<p class="validation">{validation}</p>{/if}
        <footer><button type="button" disabled={busy} onclick={onClose}>Cancel</button><button class="confirm" type="submit" disabled={busy}>{busy ? 'Saving…' : 'Save settings'}</button></footer>
      </form>
    </div>
  </div>
{/if}

<style>
  .backdrop{position:fixed;z-index:110;inset:0;display:grid;place-items:center;padding:18px;background:var(--backdrop)}.modal{width:min(680px,100%);max-height:calc(100dvh - 36px);display:flex;flex-direction:column;overflow:hidden;border:1px solid var(--border-strong);border-radius:var(--radius-xl);background:var(--surface-overlay);box-shadow:var(--shadow-modal)}header{display:grid;grid-template-columns:42px 1fr auto;align-items:center;gap:11px;padding:17px 20px;border-bottom:1px solid var(--border-subtle)}header>span{width:38px;height:38px;display:grid;place-items:center;border:1px solid var(--accent-border);border-radius:11px;background:var(--accent-soft);color:var(--accent-text)}header p{margin:0;color:var(--text-faint);font-size:9px;text-transform:uppercase;letter-spacing:.1em}h2{margin:2px 0 0;color:var(--text-strong);font-size:16px}header button{width:31px;height:31px;display:grid;place-items:center;border:0;background:transparent;color:var(--text-muted)}form{padding:4px 20px 20px;overflow:auto}section{padding:14px 0;border-bottom:1px solid var(--border-subtle)}h3{margin:0 0 9px;color:var(--text-strong);font-size:11px}section>p,.section-heading p{margin:-5px 0 9px;color:var(--text-faint);font-size:9px}.grid{display:grid;grid-template-columns:repeat(3,1fr);gap:10px}.encryption-setting{max-width:310px;margin-bottom:10px}label{display:grid;gap:6px;color:var(--text-muted);font-size:10px;font-weight:650}input,select{width:100%;height:36px;padding:0 10px;border:1px solid var(--border-default);border-radius:var(--radius-md);outline:0;background:var(--surface-input);color:var(--text-strong);font-size:10.5px}.toggle-grid{display:grid;grid-template-columns:1fr 1fr;column-gap:14px}.toggle{grid-template-columns:auto 1fr;align-items:center;margin-top:10px}.toggle input{width:16px;height:16px;padding:0}.toggle input:disabled+span{opacity:.5}.folder-field{display:grid;grid-template-columns:1fr auto;gap:7px}.folder-field button,footer button,.check-update,.credential-row button{padding:0 12px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--surface-raised);color:var(--text-default);font-size:10px;font-weight:650}.check-update{height:34px;margin-top:10px}.section-heading{display:flex;justify-content:space-between;align-items:flex-start}.restart-badge{padding:4px 7px;border:1px solid var(--accent-border);border-radius:999px;background:var(--accent-soft);color:var(--accent-text);font-size:9px;font-weight:700}.runtime-status{display:flex;flex-wrap:wrap;gap:5px;margin-top:11px}.runtime-status span{padding:4px 6px;border-radius:5px;background:var(--surface-raised);color:var(--text-faint);font-size:8.5px}.proxy-fields{margin-top:11px}.credential-row{display:flex;align-items:center;gap:7px;margin-top:11px}.credential-row div{display:grid;flex:1;gap:2px}.credential-row strong{color:var(--text-muted);font-size:10px}.credential-row span{color:var(--text-faint);font-size:9px}.credential-row button{height:32px}.policy-note,.status-line{margin:10px 0 0!important;padding:8px;border-radius:var(--radius-md);background:var(--surface-raised);line-height:1.45}.status-error{color:var(--danger)!important}.validation{color:var(--danger);font-size:10px}footer{display:flex;justify-content:flex-end;gap:8px;margin-top:16px}footer button{height:36px}.confirm{min-width:112px;border-color:transparent!important;background:var(--accent)!important;color:#fff!important}@media(max-width:600px){.grid,.toggle-grid{grid-template-columns:1fr}.credential-row{align-items:stretch;flex-direction:column}}
</style>
