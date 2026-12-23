<script lang="ts">
  /**
   * Lumen Player mark: the picture and the timeline under it.
   * 32-unit grid, one corner policy. Mono (currentColor); `accent` paints
   * the watched part of the track and the playhead in the focal colour.
   */
  interface Props {
    size?: number;
    class?: string;
    accent?: boolean;
  }
  let { size = 20, class: className = '', accent = true }: Props = $props();
  const hot = $derived(accent ? 'var(--color-accent)' : 'currentColor');
</script>

<svg width={size} height={size} viewBox="0 0 32 32" class={className} aria-hidden="true">
  <rect x="3" y="7" width="26" height="12" rx="2" fill="currentColor" />
  <rect x="3" y="23" width="26" height="2.5" rx="1.25" fill="currentColor" opacity="0.3" />
  <rect x="3" y="23" width="12" height="2.5" rx="1.25" fill={hot} />
  <circle cx="15" cy="24.25" r="2.75" fill={hot} />
</svg>
