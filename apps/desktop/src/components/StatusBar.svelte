<script lang="ts">
  import type { AggregateStats } from '../bridge';
  import { formatSpeed } from '../lib/format';
  import Icon from './Icon.svelte';
  interface Props { aggregate: AggregateStats }
  let { aggregate }:Props=$props();
</script>
<footer class="status-bar"><span><i></i>{aggregate.activeTorrents} active</span><span><Icon name="download" size={12}/>{formatSpeed(aggregate.downloadSpeedBps)}</span><span><Icon name="upload" size={12}/>{formatSpeed(aggregate.uploadSpeedBps)}</span><span><Icon name="peers" size={12}/>{aggregate.peersConnected} peers</span><small>BitTorrent v1</small></footer>
<style>
  .status-bar{height:34px;display:flex;align-items:center;gap:18px;padding:0 21px;border-top:1px solid var(--border-subtle);background:var(--status-bg);color:var(--text-faint);font-size:9px}.status-bar span{display:inline-flex;align-items:center;gap:5px}.status-bar i{width:6px;height:6px;border-radius:50%;background:var(--success);box-shadow:0 0 0 3px var(--success-soft)}small{margin-left:auto;color:var(--text-ghost);font-size:8.5px}@media(max-width:560px){.status-bar{gap:12px;padding:0 13px}.status-bar span:nth-of-type(4),small{display:none}}
</style>
