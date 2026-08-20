<script lang="ts">
  interface Props {
    size?: number;
  }
  let { size = 34 }: Props = $props();
</script>

<svg width={size} height={size} viewBox="0 0 40 40" role="img" aria-label="BitQuarry">
  <defs>
    <linearGradient id="quarry-gradient" x1="7" y1="5" x2="34" y2="36" gradientUnits="userSpaceOnUse">
      <stop stop-color="#9b8cff"></stop>
      <stop offset="1" stop-color="#5d4ed2"></stop>
    </linearGradient>
  </defs>
  <rect x="2" y="2" width="36" height="36" rx="11" fill="url(#quarry-gradient)"></rect>
  <path d="M12 11h9.2c4.5 0 7.3 2.1 7.3 5.5 0 2-1 3.6-2.8 4.5 2.5.8 3.8 2.7 3.8 5.1 0 4-3.2 6.4-8.2 6.4H12V11Zm8.6 8c2 0 3.1-.8 3.1-2.3 0-1.4-1.1-2.2-3.1-2.2h-3.9V19h3.9Zm.5 9.8c2.3 0 3.5-1 3.5-2.8s-1.2-2.7-3.5-2.7h-4.4v5.5h4.4Z" fill="white"></path>
</svg>
