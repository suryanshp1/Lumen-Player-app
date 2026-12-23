<script lang="ts">
  import Icon from './Icon.svelte';
  import { formatRelativeTime } from '../lib/format';
  import type { LibraryItem, WatchHistoryEntry } from '../lib/types';

  export interface PaletteAction {
    id: string;
    label: string;
    group: string;
    shortcut?: string;
    run: () => void;
  }

  interface Props {
    open: boolean;
    actions: PaletteAction[];
    libraryItems: LibraryItem[];
    historyEntries?: WatchHistoryEntry[];
    onClose: () => void;
    onPlayItem: (path: string) => void;
    onReplayHistory?: (entry: WatchHistoryEntry, startOver: boolean) => void;
  }

  let {
    open,
    actions,
    libraryItems,
    historyEntries = [],
    onClose,
    onPlayItem,
    onReplayHistory,
  }: Props = $props();
  let query = $state('');
  let activeIndex = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (open) {
      query = '';
      activeIndex = 0;
      queueMicrotask(() => inputEl?.focus());
    }
  });

  const filteredActions = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return actions;
    return actions.filter(
      (a) => a.label.toLowerCase().includes(q) || a.group.toLowerCase().includes(q)
    );
  });

  const filteredMedia = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return libraryItems.slice(0, 5);
    return libraryItems.filter((m) => m.title.toLowerCase().includes(q)).slice(0, 6);
  });

  const filteredHistory = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const libPaths = new Set(filteredMedia.map((m) => m.path));
    const pool = historyEntries.filter(
      (h) => h.availability !== 'missing' && !h.needs_reauth && !libPaths.has(h.target_key)
    );
    if (!q) return pool.slice(0, 3);
    return pool
      .filter(
        (h) =>
          h.title.toLowerCase().includes(q) ||
          (h.series_name ?? '').toLowerCase().includes(q)
      )
      .slice(0, 5);
  });

  const totalResults = $derived(
    filteredActions.length + filteredHistory.length + filteredMedia.length
  );

  $effect(() => {
    if (activeIndex >= totalResults) {
      activeIndex = Math.max(0, totalResults - 1);
    }
  });

  function runAtIndex(idx: number) {
    if (idx < filteredActions.length) {
      const act = filteredActions[idx];
      if (act) {
        act.run();
        onClose();
      }
      return;
    }
    const afterActions = idx - filteredActions.length;
    if (afterActions < filteredHistory.length) {
      const entry = filteredHistory[afterActions];
      if (entry && onReplayHistory) {
        onReplayHistory(entry, false);
        onClose();
      }
      return;
    }
    const item = filteredMedia[afterActions - filteredHistory.length];
    if (item) {
      onPlayItem(item.path);
      onClose();
    }
  }

  function handlePaletteKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
    } else if (e.key === 'ArrowDown' && totalResults > 0) {
      e.preventDefault();
      activeIndex = (activeIndex + 1) % totalResults;
    } else if (e.key === 'ArrowUp' && totalResults > 0) {
      e.preventDefault();
      activeIndex = (activeIndex - 1 + totalResults) % totalResults;
    } else if (e.key === 'Enter' && totalResults > 0) {
      e.preventDefault();
      runAtIndex(activeIndex);
    }
  }
</script>

{#if open}
  <div
    class="fixed inset-0 z-[70] flex items-start justify-center bg-black/55 px-4 pb-4 pt-[clamp(16px,10vh,96px)] backdrop-blur-sm"
    role="dialog"
    aria-modal="true"
    aria-label="Commands"
    tabindex="-1"
    onclick={(e) => {
      if (e.target === e.currentTarget) onClose();
    }}
    onkeydown={handlePaletteKeydown}
  >
    <div class="chrome-solid flex max-h-full w-[min(540px,100%)] flex-col overflow-hidden rounded-2xl">
      <div class="flex shrink-0 items-center gap-3 border-b border-line px-4 py-3 transition-colors focus-within:border-accent/60">
        <Icon name="search" size={16} class="shrink-0 text-ink-3" />
        <input
          bind:this={inputEl}
          bind:value={query}
          oninput={() => (activeIndex = 0)}
          placeholder="Search commands or library…"
          aria-label="Search commands or library"
          class="flex-1 bg-transparent text-[13.5px] text-ink placeholder:text-ink-4 outline-none focus-visible:outline-none"
        />
        <kbd class="rounded bg-white/8 px-1.5 py-0.5 text-[10.5px] text-ink-3">Esc</kbd>
      </div>

      <div class="min-h-0 flex-1 space-y-3 overflow-y-auto p-2" style="max-height: min(380px, calc(100vh - 120px));">
        {#if filteredActions.length > 0}
          <div>
            <div class="label px-2.5 pb-1 pt-0.5">Commands</div>
            {#each filteredActions as act, i}
              <button
                type="button"
                class={`flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left text-[13px] transition-colors ${
                  activeIndex === i ? 'bg-white/12' : 'hover:bg-white/8'
                }`}
                onmouseenter={() => (activeIndex = i)}
                onclick={() => runAtIndex(i)}
              >
                <span class="flex items-center gap-3">
                  <span class="min-w-[60px] text-[12px] text-ink-3">{act.group}</span>
                  <span class="text-ink">{act.label}</span>
                </span>
                {#if act.shortcut}
                  <kbd class="rounded bg-white/8 px-1.5 py-0.5 text-[11px] text-ink-3">
                    {act.shortcut}
                  </kbd>
                {/if}
              </button>
            {/each}
          </div>
        {/if}

        {#if filteredHistory.length > 0}
          <div>
            <div class="label px-2.5 pb-1 pt-0.5">Recent history</div>
            {#each filteredHistory as entry, i}
              <button
                type="button"
                class={`flex w-full items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left text-[13px] transition-colors ${
                  activeIndex === filteredActions.length + i ? 'bg-white/12' : 'hover:bg-white/8'
                }`}
                onmouseenter={() => (activeIndex = filteredActions.length + i)}
                onclick={() => runAtIndex(filteredActions.length + i)}
              >
                <span class="truncate text-ink">{entry.title}</span>
                <span class="tabular shrink-0 text-[11.5px] text-ink-3">
                  {formatRelativeTime(entry.last_played_at)}
                </span>
              </button>
            {/each}
          </div>
        {/if}

        {#if filteredMedia.length > 0}
          <div>
            <div class="label px-2.5 pb-1 pt-0.5">Library</div>
            {#each filteredMedia as item, i}
              <button
                type="button"
                class={`flex w-full items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left text-[13px] transition-colors ${
                  activeIndex === filteredActions.length + filteredHistory.length + i
                    ? 'bg-white/12'
                    : 'hover:bg-white/8'
                }`}
                onmouseenter={() =>
                  (activeIndex = filteredActions.length + filteredHistory.length + i)}
                onclick={() => runAtIndex(filteredActions.length + filteredHistory.length + i)}
              >
                <span class="truncate text-ink">{item.title}</span>
                <span class="shrink-0 text-[11.5px] text-ink-3">
                  {item.is_hdr ? 'HDR' : item.video_codec ? item.video_codec.toUpperCase() : item.category}
                </span>
              </button>
            {/each}
          </div>
        {/if}

        {#if filteredActions.length === 0 && filteredHistory.length === 0 && filteredMedia.length === 0}
          <div class="py-10 text-center text-[13px] text-ink-3">No matches found.</div>
        {/if}
      </div>
    </div>
  </div>
{/if}
