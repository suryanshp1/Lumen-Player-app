<script lang="ts">
  import Icon from './Icon.svelte';
  import * as api from '../lib/api';
  import {
    formatRelativeTime,
    formatTime,
    historyDateGroup,
    posterHue,
    resolutionLabel,
    type HistoryDateGroup,
  } from '../lib/format';
  import type { HistoryFilter, WatchHistoryEntry } from '../lib/types';

  interface Props {
    entries: WatchHistoryEntry[];
    incognito: boolean;
    onReplay: (entry: WatchHistoryEntry, startOver: boolean) => void;
    onHistoryChanged: () => void;
    onToast: (msg: string) => void;
  }

  let { entries, incognito, onReplay, onHistoryChanged, onToast }: Props = $props();

  let search = $state('');
  let filter = $state<HistoryFilter>('all');
  let localEntries = $state<WatchHistoryEntry[]>([]);
  let loading = $state(false);
  let confirmingClear = $state(false);
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let querySeq = 0;

  const FILTER_OPTIONS: { id: HistoryFilter; label: string }[] = [
    { id: 'all', label: 'All' },
    { id: 'in_progress', label: 'In progress' },
    { id: 'completed', label: 'Watched' },
    { id: 'local', label: 'Local' },
    { id: 'remote', label: 'Remote' },
  ];

  const GROUP_ORDER: HistoryDateGroup[] = ['Today', 'Yesterday', 'This week', 'Earlier'];

  $effect(() => {
    // Sync initial/refreshed entries from parent when no active query filter is overriding.
    if (filter === 'all' && !search.trim()) {
      localEntries = entries;
    }
  });

  $effect(() => {
    return () => {
      if (searchTimer) {
        clearTimeout(searchTimer);
        searchTimer = null;
      }
      querySeq++;
    };
  });

  function clearSearchTimer() {
    if (searchTimer) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
  }

  function syncImmediateAllEntries() {
    querySeq++;
    loading = false;
    localEntries = entries;
  }

  async function runQuery(nextFilter: HistoryFilter, nextSearch: string) {
    const seq = ++querySeq;
    if (!api.isTauriRuntime()) {
      loading = false;
      const q = nextSearch.trim().toLowerCase();
      localEntries = entries.filter((e) => {
        if (nextFilter === 'in_progress' && (e.watched || e.position_sec < 5)) return false;
        if (nextFilter === 'completed' && !e.watched) return false;
        if (nextFilter === 'local' && e.source_kind !== 'local') return false;
        if (nextFilter === 'remote' && e.source_kind === 'local') return false;
        if (!q) return true;
        return (
          e.title.toLowerCase().includes(q) ||
          (e.series_name ?? '').toLowerCase().includes(q) ||
          e.display_target.toLowerCase().includes(q)
        );
      });
      return;
    }
    loading = true;
    try {
      const rows = await api.queryHistory(nextFilter, nextSearch.trim() || undefined, 200);
      if (seq !== querySeq) return;
      localEntries = rows;
    } catch (e) {
      if (seq === querySeq) {
        onToast(`History query failed: ${e}`);
      }
    } finally {
      if (seq === querySeq) {
        loading = false;
      }
    }
  }

  function handleSearchInput(val: string) {
    search = val;
    clearSearchTimer();
    if (filter === 'all' && !val.trim()) {
      syncImmediateAllEntries();
      runQuery('all', '');
      return;
    }
    searchTimer = setTimeout(() => {
      searchTimer = null;
      runQuery(filter, val);
    }, 120);
  }

  function handleFilterChange(next: HistoryFilter) {
    filter = next;
    confirmingClear = false;
    clearSearchTimer();
    if (next === 'all' && !search.trim()) {
      syncImmediateAllEntries();
    }
    runQuery(next, search);
  }

  function resetFilters() {
    search = '';
    filter = 'all';
    confirmingClear = false;
    clearSearchTimer();
    syncImmediateAllEntries();
    runQuery('all', '');
  }

  async function handleToggleWatched(entry: WatchHistoryEntry) {
    if (!api.isTauriRuntime()) return;
    try {
      await api.setHistoryWatched(entry.target_key, !entry.watched);
      onHistoryChanged();
      await runQuery(filter, search);
      onToast(entry.watched ? 'Marked as unwatched' : 'Marked as watched');
    } catch (e) {
      onToast(`Update failed: ${e}`);
    }
  }

  async function handleRemove(entry: WatchHistoryEntry) {
    if (!api.isTauriRuntime()) return;
    try {
      await api.removeHistoryEntry(entry.target_key);
      localEntries = localEntries.filter((it) => it.target_key !== entry.target_key);
      onHistoryChanged();
      await runQuery(filter, search);
      onToast('Removed from history');
    } catch (e) {
      onToast(`Remove failed: ${e}`);
    }
  }

  async function handleConfirmClear() {
    if (!api.isTauriRuntime()) return;
    try {
      const removed = await api.clearHistory(true);
      confirmingClear = false;
      clearSearchTimer();
      querySeq++;
      loading = false;
      localEntries = [];
      onHistoryChanged();
      onToast(removed > 0 ? `Cleared ${removed} history item${removed === 1 ? '' : 's'}` : 'History cleared');
    } catch (e) {
      onToast(`Clear failed: ${e}`);
    }
  }

  function isResumable(entry: WatchHistoryEntry): boolean {
    return !entry.watched && entry.position_sec >= 5 && entry.duration_sec > 0;
  }

  function isBlocked(entry: WatchHistoryEntry): boolean {
    return entry.availability === 'missing' || entry.needs_reauth;
  }

  function sourceIcon(entry: WatchHistoryEntry): string {
    if (entry.source_kind === 'remote_server') return 'server';
    if (entry.source_kind === 'stream') return 'link';
    return 'film';
  }

  function buildMetaLine(entry: WatchHistoryEntry): string {
    const parts: string[] = [];
    const res = resolutionLabel(entry.width, entry.height);
    if (res) parts.push(res === '4K UHD' ? '4K' : res);
    if (entry.is_hdr) parts.push('HDR');
    if (entry.video_codec) parts.push(entry.video_codec.toUpperCase());

    if (entry.watched) {
      parts.push('Watched');
    } else if (isResumable(entry)) {
      parts.push(`${formatTime(Math.max(0, entry.duration_sec - entry.position_sec))} left`);
    } else if (entry.duration_sec > 0) {
      parts.push(formatTime(entry.duration_sec));
    }

    if (entry.play_count > 1) {
      parts.push(`Played ${entry.play_count}×`);
    }

    const loc =
      entry.source_kind === 'local'
        ? entry.display_target.split('/').slice(-2).join('/')
        : entry.display_target;
    if (loc) parts.push(loc);
    return parts.join(' · ');
  }

  const groupedEntries = $derived.by(() => {
    const buckets: Record<HistoryDateGroup, WatchHistoryEntry[]> = {
      Today: [],
      Yesterday: [],
      'This week': [],
      Earlier: [],
    };
    const now = new Date();
    for (const item of localEntries) {
      buckets[historyDateGroup(item.last_played_at, now)].push(item);
    }
    return GROUP_ORDER.map((label) => ({ label, items: buckets[label] })).filter(
      (g) => g.items.length > 0
    );
  });

  const showContinueStrip = $derived(filter === 'all' && !search.trim());

  const continueEntries = $derived.by(() => {
    if (!showContinueStrip) return [];
    return localEntries.filter((e) => isResumable(e) && !isBlocked(e)).slice(0, 4);
  });
</script>

<div class="mt-4 space-y-6">
  <!-- Toolbar: search, segmented filter, inline clear confirmation -->
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-center gap-3">
      <div class="relative w-[260px]">
        <Icon
          name="search"
          size={14}
          class="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-ink-3"
        />
        <input
          type="text"
          value={search}
          oninput={(e) => handleSearchInput((e.currentTarget as HTMLInputElement).value)}
          placeholder="Search history"
          aria-label="Search watch history"
          class="field pl-9"
        />
      </div>

      <div class="segmented" role="tablist" aria-label="Filter history">
        {#each FILTER_OPTIONS as opt}
          <button
            type="button"
            role="tab"
            aria-selected={filter === opt.id}
            class="px-3"
            onclick={() => handleFilterChange(opt.id)}
          >
            {opt.label}
          </button>
        {/each}
      </div>
    </div>

    <div class="flex items-center gap-2">
      {#if confirmingClear}
        <span class="text-[12px] text-ink-3">Clear all history and resume points?</span>
        <button type="button" class="btn btn-primary" onclick={handleConfirmClear}>
          Clear all
        </button>
        <button type="button" class="btn btn-ghost" onclick={() => (confirmingClear = false)}>
          Cancel
        </button>
      {:else if entries.length > 0 || localEntries.length > 0}
        <button
          type="button"
          class="btn btn-ghost text-ink-2 hover:text-ink"
          onclick={() => (confirmingClear = true)}
        >
          <Icon name="trash" size={13} />
          Clear history
        </button>
      {/if}
    </div>
  </div>

  {#if loading && localEntries.length === 0}
    <div class="py-12 text-center text-[13px] text-ink-3">Loading history…</div>
  {:else if localEntries.length === 0}
    <div class="flex min-h-[320px] flex-col items-start justify-center rounded-xl border border-dashed border-line-strong bg-surface/50 px-10 py-14">
      <Icon name="clock" size={28} class="mb-4 text-ink-3" />
      <h2 class="ts-title text-[20px] text-ink">
        {search.trim() || filter !== 'all' ? 'No matching history items' : 'No watch history yet'}
      </h2>
      <p class="mt-2 max-w-[460px] text-[13.5px] leading-relaxed text-ink-2">
        {#if search.trim() || filter !== 'all'}
          Try clearing your search or switching back to All.
        {:else if incognito}
          History is paused right now. Press <kbd class="rounded bg-raised px-1.5 py-0.5 text-[11px] text-ink">⌘⇧I</kbd> to resume recording played videos.
        {:else}
          Videos you play — local files, media servers, and streams — appear here automatically with your last position. Stream tokens are never saved to disk.
        {/if}
      </p>
      {#if search.trim() || filter !== 'all'}
        <button
          type="button"
          class="btn btn-quiet mt-5"
          onclick={resetFilters}
        >
          Reset filters
        </button>
      {/if}
    </div>
  {:else}
    <div class="space-y-6">
      {#if continueEntries.length > 0}
        <section aria-label="Continue watching">
          <div class="mb-2.5 flex items-baseline justify-between gap-2">
            <div class="label">Continue watching</div>
            <button
              type="button"
              class="text-[11.5px] text-ink-3 transition-colors hover:text-ink"
              onclick={() => handleFilterChange('in_progress')}
            >
              View all in progress
            </button>
          </div>
          <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
            {#each continueEntries as entry (entry.target_key)}
              <div class="group relative">
                <button
                  type="button"
                  class="group/card w-full text-left focus-visible:outline-none"
                  onclick={() => onReplay(entry, false)}
                >
                  <div
                    class="relative aspect-video w-full overflow-hidden rounded-lg border border-line transition-colors duration-150 group-hover:border-line-strong group-focus-visible/card:ring-2 group-focus-visible/card:ring-accent"
                    style={`background: linear-gradient(165deg, ${posterHue(entry.title)[0]} 0%, ${posterHue(entry.title)[1]} 100%);`}
                  >
                    <div class="flex h-full flex-col justify-between p-3">
                      <div class="flex items-center justify-between gap-2 text-[11px] text-ink-3">
                        <div class="flex min-w-0 items-center gap-1.5">
                          <Icon name={sourceIcon(entry)} size={13} class="shrink-0 text-ink-3" />
                          {#if entry.availability === 'cloud'}
                            <span class="rounded bg-ground/75 px-1.5 py-0.5 text-[10px] leading-none text-ink-2">
                              Cloud only
                            </span>
                          {/if}
                        </div>
                        <span class="tabular shrink-0 transition-opacity duration-100 group-hover:opacity-0 group-focus-within:opacity-0">
                          {#if resolutionLabel(entry.width, entry.height)}
                            {resolutionLabel(entry.width, entry.height) === '4K UHD'
                              ? '4K'
                              : resolutionLabel(entry.width, entry.height)}
                          {/if}
                          {#if entry.is_hdr}
                            {resolutionLabel(entry.width, entry.height) ? ' · ' : ''}HDR
                          {/if}
                        </span>
                      </div>

                      <div class="min-w-0">
                        {#if entry.season != null && entry.episode != null}
                          <div class="tabular mb-0.5 text-[10.5px] text-accent">
                            S{String(entry.season).padStart(2, '0')}E{String(entry.episode).padStart(2, '0')}
                          </div>
                        {/if}
                        <div class="line-clamp-2 text-[13.5px] font-medium leading-snug text-ink">
                          {entry.title}
                        </div>
                      </div>
                    </div>

                    <div class="absolute inset-0 flex items-center justify-center bg-black/35 opacity-0 transition-opacity duration-150 group-hover:opacity-100">
                      <div class="flex h-9 w-9 items-center justify-center rounded-full bg-accent text-accent-ink">
                        <Icon name="play" size={15} />
                      </div>
                    </div>

                    <div class="absolute inset-x-0 bottom-0 h-[3px] bg-black/55">
                      <div
                        class="h-full bg-accent"
                        style={`width: ${Math.min(100, (entry.position_sec / entry.duration_sec) * 100)}%`}
                      ></div>
                    </div>
                  </div>

                  <div class="tabular mt-1.5 flex items-center justify-between gap-2 text-[11.5px] text-ink-3">
                    <span>{formatTime(Math.max(0, entry.duration_sec - entry.position_sec))} left</span>
                    <span>{formatRelativeTime(entry.last_played_at)}</span>
                  </div>
                </button>

                <button
                  type="button"
                  class="icon-btn pointer-events-none absolute right-2 top-2 h-6 w-6 bg-ground/75 opacity-0 transition-[opacity,background-color,color] duration-100 hover:bg-hover hover:text-ink group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100"
                  title="Start over"
                  aria-label={`Start ${entry.title} over`}
                  onclick={() => onReplay(entry, true)}
                >
                  <Icon name="rewind" size={12} />
                </button>
              </div>
            {/each}
          </div>
        </section>
      {/if}

      {#each groupedEntries as group (group.label)}
        <section>
          <div class="label mb-2">{group.label}</div>
          <div class="divide-y divide-line border-y border-line">
            {#each group.items as entry (entry.target_key)}
              <div class="group flex items-center gap-4 py-3 transition-colors hover:bg-surface/60">
                <!-- Clickable primary info area -->
                <button
                  type="button"
                  class="flex min-w-0 flex-1 items-center gap-3.5 text-left focus-visible:outline-none"
                  onclick={() => onReplay(entry, false)}
                >
                  <div class="relative flex h-9 w-14 shrink-0 items-center justify-center overflow-hidden rounded-md border border-line bg-raised">
                    <Icon
                      name={sourceIcon(entry)}
                      size={15}
                      class={isBlocked(entry) ? 'text-ink-4' : 'text-ink-2'}
                    />
                    {#if isResumable(entry)}
                      <div class="absolute inset-x-0 bottom-0 h-[2px] bg-black/55">
                        <div
                          class="h-full bg-accent"
                          style={`width: ${Math.min(100, (entry.position_sec / entry.duration_sec) * 100)}%`}
                        ></div>
                      </div>
                    {:else if entry.watched}
                      <div class="absolute bottom-1 right-1 flex h-3.5 w-3.5 items-center justify-center rounded-full bg-ground/80 text-ink-2">
                        <Icon name="check" size={9} stroke={2.5} />
                      </div>
                    {/if}
                  </div>

                  <div class="min-w-0 flex-1">
                    <div class="flex flex-wrap items-center gap-2">
                      <span
                        class={`truncate text-[13.5px] font-medium ${
                          isBlocked(entry) ? 'text-ink-3' : 'text-ink group-hover:text-ink'
                        }`}
                      >
                        {entry.title}
                      </span>
                      {#if entry.season != null && entry.episode != null}
                        <span class="tabular shrink-0 text-[11.5px] text-accent">
                          S{String(entry.season).padStart(2, '0')}E{String(entry.episode).padStart(2, '0')}
                        </span>
                      {/if}
                      {#if entry.availability === 'missing'}
                        <span class="shrink-0 rounded bg-raised px-1.5 py-0.5 text-[10.5px] font-medium text-accent">
                          File missing
                        </span>
                      {:else if entry.availability === 'cloud'}
                        <span class="shrink-0 rounded bg-raised px-1.5 py-0.5 text-[10.5px] text-ink-2">
                          Cloud only
                        </span>
                      {:else if entry.needs_reauth}
                        <span class="shrink-0 rounded bg-raised px-1.5 py-0.5 text-[10.5px] font-medium text-accent">
                          Re-open URL
                        </span>
                      {/if}
                    </div>
                    <div class="tabular mt-0.5 truncate text-[11.5px] text-ink-3">
                      {buildMetaLine(entry)}
                    </div>
                  </div>
                </button>

                <!-- Actions + timestamp -->
                <div class="flex shrink-0 items-center gap-1.5">
                  <div class="flex items-center gap-1 opacity-0 transition-opacity duration-100 group-hover:opacity-100 group-focus-within:opacity-100">
                    {#if isResumable(entry) && !isBlocked(entry)}
                      <button
                        type="button"
                        class="btn btn-ghost h-7 px-2 text-[11.5px]"
                        title="Start from beginning"
                        onclick={() => onReplay(entry, true)}
                      >
                        <Icon name="rewind" size={12} />
                        Start over
                      </button>
                    {/if}
                    <button
                      type="button"
                      class="icon-btn h-7 w-7"
                      title={entry.watched ? 'Mark as unwatched' : 'Mark as watched'}
                      aria-label={entry.watched ? `Mark ${entry.title} as unwatched` : `Mark ${entry.title} as watched`}
                      onclick={() => handleToggleWatched(entry)}
                    >
                      <Icon name="check" size={14} class={entry.watched ? 'text-accent' : ''} />
                    </button>
                    <button
                      type="button"
                      class="icon-btn h-7 w-7 hover:text-accent"
                      title="Remove from history"
                      aria-label={`Remove ${entry.title} from history`}
                      onclick={() => handleRemove(entry)}
                    >
                      <Icon name="trash" size={14} />
                    </button>
                  </div>
                  <span class="tabular w-[64px] text-right text-[11.5px] text-ink-3">
                    {formatRelativeTime(entry.last_played_at)}
                  </span>
                </div>
              </div>
            {/each}
          </div>
        </section>
      {/each}
    </div>
  {/if}
</div>
