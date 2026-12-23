<script lang="ts">
  import Icon from './Icon.svelte';
  import type { GestureHudState } from '../lib/types';

  interface Props {
    state: GestureHudState | null;
  }

  let { state }: Props = $props();
</script>

{#if state}
  <div class="pointer-events-none fixed left-1/2 top-1/2 z-[65] -translate-x-1/2 -translate-y-1/2">
    <div class="chrome-solid flex min-w-[144px] flex-col items-center gap-1.5 rounded-2xl px-5 py-3.5 text-center">
      <Icon name={state.icon} size={20} class="text-accent" />
      <div class="text-[11.5px] font-medium text-ink-3">{state.label}</div>
      <div class="font-mono-tech text-[16px] font-semibold text-ink">{state.value}</div>
      {#if typeof state.progress === 'number'}
        <div class="mt-0.5 h-1 w-28 overflow-hidden rounded-full bg-white/15">
          <div
            class="h-full rounded-full bg-accent transition-[width] duration-75"
            style={`width: ${Math.max(0, Math.min(100, state.progress))}%`}
          ></div>
        </div>
      {/if}
    </div>
  </div>
{/if}
