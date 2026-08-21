<script lang="ts">
  interface Props {
    active: boolean;
    itemCount: number;
  }

  let { active, itemCount }: Props = $props();
</script>

{#if active}
  <div class="drop-overlay" role="status" aria-live="polite">
    <div>
      <span aria-hidden="true">↓</span>
      <strong>Drop torrent files to add them</strong>
      <p>{itemCount} item{itemCount === 1 ? '' : 's'} detected</p>
    </div>
  </div>
{/if}

<style>
  .drop-overlay {
    position: fixed;
    z-index: 180;
    inset: 12px;
    display: grid;
    place-items: center;
    border: 2px dashed var(--accent-border);
    border-radius: var(--radius-xl);
    background: color-mix(in srgb, var(--surface-overlay) 92%, transparent);
    box-shadow: var(--shadow-modal);
    pointer-events: none;
  }

  .drop-overlay > div {
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: 28px;
    color: var(--text-strong);
    text-align: center;
  }

  span {
    width: 48px;
    height: 48px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: 26px;
  }

  strong {
    font-size: 15px;
  }

  p {
    margin: 0;
    color: var(--text-muted);
    font-size: 11px;
  }
</style>
