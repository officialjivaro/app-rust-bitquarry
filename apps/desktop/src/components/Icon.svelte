<script lang="ts">
  import { ICON_PATHS, type IconName } from './icons';

  interface Props {
    name: IconName;
    size?: number;
    label?: string;
    strokeWidth?: number;
  }

  let { name, size = 18, label, strokeWidth = 1.8 }: Props = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={strokeWidth}
  stroke-linecap="round"
  stroke-linejoin="round"
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : 'true'}
>
  {#each ICON_PATHS[name] as path}
    <path d={path}></path>
  {/each}
</svg>
