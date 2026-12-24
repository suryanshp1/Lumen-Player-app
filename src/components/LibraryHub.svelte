<script lang="ts">
  import { untrack } from 'svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import Icon from './Icon.svelte';
  import Mark from './Mark.svelte';
  import HistoryView from './HistoryView.svelte';
  import * as api from '../lib/api';
  import { formatBytes, formatTime, posterHue, resolutionLabel } from '../lib/format';
  import type {
    AiEnvironmentStatus,
    CastProfile,
    CastServerInfo,
    DiscoveredCastDevice,
    GestureConfig,
    HardwareCapabilities,
    HubSection,
    LibraryItem,
    MediaServerConfig,
    RemoteMediaItem,
    ShortcutPreset,
    WatchHistoryEntry,
    WatchedFolder,
  } from '../lib/types';

  interface Props {
    section: HubSection;
    libraryItems: LibraryItem[];
    historyEntries: WatchHistoryEntry[];
    watchedFolders: WatchedFolder[];
    mediaServers: MediaServerConfig[];
    castProfiles: CastProfile[];
    capabilities: HardwareCapabilities | null;
    incognito: boolean;
    shortcutPreset: ShortcutPreset;
    gestureConfig: GestureConfig;
    hasActivePlayback: boolean;
    syncingLibrary: boolean;
    onSelectSection: (s: HubSection) => void;
    onShortcutPresetChange: (preset: ShortcutPreset) => void;
    onGestureConfigChange: (next: GestureConfig) => void;
    onPlayMedia: (path: string) => void;
    onPlayRemote: (serverId: string, item: RemoteMediaItem) => void;
    onReplayHistory: (entry: WatchHistoryEntry, startOver: boolean) => void;
    onOpenFile: () => void;
    onOpenUrl: () => void;
    onOpenPalette: () => void;
    onReturnToPlayer: () => void;
    onLibraryChanged: () => void;
    onRefreshLibrary: () => void;
    onHistoryChanged: () => void;
    onServersChanged: (list: MediaServerConfig[]) => void;
    onToast: (msg: string) => void;
  }

  let {
    section,
    libraryItems,
    historyEntries,
    watchedFolders,
    mediaServers,
    castProfiles,
    capabilities,
    incognito,
    shortcutPreset,
    gestureConfig,
    hasActivePlayback,
    syncingLibrary,
    onSelectSection,
    onShortcutPresetChange,
    onGestureConfigChange,
    onPlayMedia,
    onPlayRemote,
    onReplayHistory,
    onOpenFile,
    onOpenUrl,
    onOpenPalette,
    onReturnToPlayer,
    onLibraryChanged,
    onRefreshLibrary,
    onHistoryChanged,
    onServersChanged,
    onToast,
  }: Props = $props();

  let search = $state('');
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let localItems = $state<LibraryItem[]>([]);
  let aiStatus = $state<AiEnvironmentStatus | null>(null);
  let castDevices = $state<DiscoveredCastDevice[]>([]);
  let castServer = $state<CastServerInfo | null>(null);
  let castRetryTimer: ReturnType<typeof setTimeout> | null = null;
  let scanningCast = $state(false);
  let indexingFolder = $state(false);
  let extractingWav = $state(false);
  let exportingDiag = $state(false);

  async function handleExportDiagnostics() {
    if (!api.isTauriRuntime()) {
      onToast('Diagnostic export requires the macOS desktop app');
      return;
    }
    exportingDiag = true;
    try {
      const savedPath = await api.exportDiagnosticReport();
      onToast(`Saved diagnostics: ${savedPath.split('/').pop()}`);
    } catch (e) {
      onToast(`Export failed: ${e}`);
    } finally {
      exportingDiag = false;
    }
  }

  // Add server & live Direct Play browse state
  let showServerForm = $state(false);
  let srvName = $state('');
  let srvType = $state('jellyfin');
  let srvUrl = $state('http://192.168.1.10:8096');
  let srvUser = $state('');
  let srvToken = $state('');
  let activeServer = $state<MediaServerConfig | null>(null);
  let remoteItems = $state<RemoteMediaItem[]>([]);
  let remoteSearch = $state('');
  let remoteBusy = $state(false);
  let testingServerId = $state<string | null>(null);

  const POSTER_SECTIONS: readonly HubSection[] = ['all', 'movie', 'series', 'anime', 'home'];

  const navGroups = [
    {
      label: 'Library',
      items: [
        { id: 'history' as HubSection, label: 'History', icon: 'clock' },
        { id: 'all' as HubSection, label: 'All media', icon: 'library' },
        { id: 'movie' as HubSection, label: 'Movies', icon: 'film' },
        { id: 'series' as HubSection, label: 'Series', icon: 'tv' },
        { id: 'anime' as HubSection, label: 'Anime', icon: 'anime' },
        { id: 'home' as HubSection, label: 'Home videos', icon: 'camera' },
      ],
    },
    {
      label: 'Sources & tools',
      items: [
        { id: 'folders' as HubSection, label: 'Folders', icon: 'folder' },
        { id: 'servers' as HubSection, label: 'Servers & NAS', icon: 'server' },
        { id: 'cast' as HubSection, label: 'Cast & remote', icon: 'cast' },
        { id: 'ai' as HubSection, label: 'Local AI', icon: 'ai' },
        { id: 'settings' as HubSection, label: 'Settings', icon: 'settings' },
      ],
    },
  ];

  const sectionTitles: Record<HubSection, string> = {
    history: 'History',
    all: 'All media',
    movie: 'Movies',
    series: 'Series',
    anime: 'Anime',
    home: 'Home videos',
    folders: 'Folders',
    servers: 'Servers & NAS',
    cast: 'Cast & remote',
    ai: 'Local AI',
    settings: 'Settings',
  };

  $effect(() => {
    const items = libraryItems;
    untrack(() => {
      if (!api.isTauriRuntime() || (section === 'all' && !search.trim())) {
        localItems = items;
        return;
      }
      if (POSTER_SECTIONS.includes(section)) {
        const cat = section;
        const q = search;
        api.queryLibrary(cat, q).then((rows) => {
          if (section === cat && search === q) {
            localItems = rows;
          }
        }).catch(() => {});
      }
    });
  });

  $effect(() => {
    if (!api.isTauriRuntime()) return;
    if (section === 'ai' && !aiStatus) {
      api.getAiStatus().then((st) => (aiStatus = st)).catch(() => {});
    }
    if (section === 'cast' && !castServer) {
      const fetchCast = () => {
        api
          .getCastServerInfo()
          .then((s) => {
            castServer = s;
            if (castRetryTimer) {
              clearTimeout(castRetryTimer);
              castRetryTimer = null;
            }
          })
          .catch(() => {
            if (section === 'cast' && !castServer) {
              if (castRetryTimer) clearTimeout(castRetryTimer);
              castRetryTimer = setTimeout(fetchCast, 1500);
            }
          });
      };
      fetchCast();
    }
    return () => {
      if (castRetryTimer) {
        clearTimeout(castRetryTimer);
        castRetryTimer = null;
      }
    };
  });

  function handleSearchInput(val: string) {
    search = val;
    if (!api.isTauriRuntime()) return;
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(async () => {
      const cat = POSTER_SECTIONS.includes(section)
        ? section
        : 'all';
      localItems = await api.queryLibrary(cat, search);
    }, 120);
  }

  async function switchCategory(s: HubSection) {
    onSelectSection(s);
    if (api.isTauriRuntime() && POSTER_SECTIONS.includes(s)) {
      localItems = await api.queryLibrary(s, search);
    } else if (s === 'history') {
      onHistoryChanged();
    }
  }

  async function handleAddFolder() {
    if (!api.isTauriRuntime()) {
      onToast('Folder indexing requires the macOS app');
      return;
    }
    const selected = await open({ directory: true, multiple: false });
    if (typeof selected === 'string') {
      indexingFolder = true;
      try {
        const count = await api.addLibraryFolder(selected);
        onToast(`Indexed ${count} video${count === 1 ? '' : 's'}`);
        onLibraryChanged();
        localItems = await api.queryLibrary('all', search);
      } catch (e) {
        onToast(`Folder scan failed: ${e}`);
      } finally {
        indexingFolder = false;
      }
    }
  }

  async function handleRemoveFolder(path: string) {
    if (!api.isTauriRuntime()) return;
    await api.removeLibraryFolder(path);
    onLibraryChanged();
    onToast('Folder removed');
  }

  async function saveServer() {
    if (!srvName.trim() || !srvUrl.trim()) {
      onToast('Enter a server name and URL');
      return;
    }
    if (!api.isTauriRuntime()) return;
    const list = await api.upsertMediaServer({
      name: srvName.trim(),
      serverType: srvType,
      baseUrl: srvUrl.trim(),
      username: srvUser.trim(),
      token: srvToken.trim(),
    });
    onServersChanged(list);
    srvName = '';
    srvToken = '';
    showServerForm = false;
    onToast('Server saved');
  }

  async function removeServer(id: string) {
    if (!api.isTauriRuntime()) return;
    const list = await api.deleteMediaServer(id);
    onServersChanged(list);
    if (activeServer?.id === id) {
      activeServer = null;
      remoteItems = [];
    }
    onToast('Server removed');
  }

  async function testServerConn(srv: MediaServerConfig) {
    if (!api.isTauriRuntime()) return;
    testingServerId = srv.id;
    try {
      const h = await api.testMediaServer(srv.id);
      onToast(`${h.server_name} (${h.version}) is online`);
    } catch (e) {
      onToast(`Connection failed: ${e}`);
    } finally {
      testingServerId = null;
    }
  }

  async function openServerBrowser(srv: MediaServerConfig, q = '') {
    if (!api.isTauriRuntime()) return;
    activeServer = srv;
    remoteBusy = true;
    try {
      remoteItems = await api.browseMediaServer(srv.id, q.trim() || undefined);
      if (remoteItems.length === 0) onToast(`No videos returned by ${srv.name}`);
    } catch (e) {
      onToast(`Browse failed: ${e}`);
      remoteItems = [];
    } finally {
      remoteBusy = false;
    }
  }

  async function scanCast() {
    if (!api.isTauriRuntime()) return;
    scanningCast = true;
    try {
      castDevices = await api.discoverCastDevices();
      onToast(
        castDevices.length > 0
          ? `Found ${castDevices.length} device${castDevices.length === 1 ? '' : 's'} on your network`
          : 'No DLNA devices found on your network'
      );
    } finally {
      scanningCast = false;
    }
  }

  async function extractWhisperWav() {
    if (!api.isTauriRuntime()) return;
    extractingWav = true;
    try {
      const out = await api.prepareWhisperAudio();
      onToast(`Saved audio: ${out.split('/').pop()}`);
    } catch (e) {
      onToast(`${e}`);
    } finally {
      extractingWav = false;
    }
  }

  const isPosterSection = $derived(POSTER_SECTIONS.includes(section));

  const visibleCountLabel = $derived(
    isPosterSection
      ? `${localItems.length} ${localItems.length === 1 ? 'item' : 'items'}`
      : section === 'history'
        ? `${historyEntries.length} ${historyEntries.length === 1 ? 'item' : 'items'}`
        : section === 'folders'
          ? `${watchedFolders.length} ${watchedFolders.length === 1 ? 'folder' : 'folders'}`
          : section === 'servers'
            ? `${mediaServers.length} ${mediaServers.length === 1 ? 'server' : 'servers'}`
            : ''
  );
</script>

<!-- Quiet flat graphite workspace — glass is strictly reserved for floating chrome over video -->
<div class="fixed inset-0 z-30 flex bg-ground text-ink">
  <!-- Flush sidebar divided by a single hairline -->
  <aside class="flex w-[224px] shrink-0 flex-col border-r border-line bg-surface pt-11">
    <div class="flex items-center gap-2.5 px-4 pb-5 pt-2">
      <Mark size={20} accent class="text-ink" />
      <span class="ts-title text-[16px] leading-none text-ink">Lumen Player</span>
    </div>

    <nav class="flex-1 space-y-6 overflow-y-auto px-2.5 pb-4" aria-label="Library navigation">
      {#each navGroups as group}
        <div>
          <div class="label mb-1.5 px-2.5">{group.label}</div>
          <div class="space-y-0.5">
            {#each group.items as item}
              <button
                type="button"
                aria-current={section === item.id ? 'page' : undefined}
                class={`relative flex w-full items-center gap-2.5 rounded-lg px-2.5 py-[7px] text-[13px] font-medium transition-colors ${
                  section === item.id
                    ? 'bg-raised text-ink'
                    : 'text-ink-2 hover:bg-hover/60 hover:text-ink'
                }`}
                onclick={() => switchCategory(item.id)}
              >
                {#if section === item.id}
                  <span class="absolute left-0 top-1.5 bottom-1.5 w-[2px] rounded-full bg-accent"></span>
                {/if}
                <Icon
                  name={item.icon}
                  size={15}
                  class={section === item.id ? 'text-accent' : 'text-ink-3'}
                />
                <span>{item.label}</span>
              </button>
            {/each}
          </div>
        </div>
      {/each}
    </nav>

    <div class="space-y-2 border-t border-line p-3">
      {#if hasActivePlayback}
        <button
          type="button"
          class="btn btn-primary w-full justify-center"
          onclick={onReturnToPlayer}
        >
          <Icon name="play" size={13} />
          Resume playback
        </button>
      {/if}
      <button
        type="button"
        class="btn btn-ghost w-full justify-between px-2.5"
        onclick={onOpenPalette}
      >
        <span class="flex items-center gap-2 text-ink-2">
          <Icon name="command" size={13} />
          Commands
        </span>
        <kbd class="text-ink-3">⌘K</kbd>
      </button>
    </div>
  </aside>

  <!-- Main Stage (Switchboard: title + scope, toolbar row, work area) -->
  <main class="flex flex-1 flex-col overflow-y-auto pt-11">
    <div class="mx-auto w-full max-w-[1360px] flex-1 px-8 pb-12 pt-3">
      <!-- Switchboard header: title + scope on one line -->
      <div class="flex flex-wrap items-baseline justify-between gap-4 border-b border-line pb-4">
        <div class="flex items-baseline gap-3">
          <h1 class="ts-title text-[26px] leading-tight text-ink">
            {sectionTitles[section]}
          </h1>
          {#if visibleCountLabel}
            <span class="tabular text-[12.5px] text-ink-3">{visibleCountLabel}</span>
          {/if}
          {#if incognito}
            <span class="inline-flex items-center gap-1.5 text-[12px] text-accent">
              <Icon name="incognito" size={13} />
              History paused
            </span>
          {/if}
        </div>

        <div class="flex items-center gap-2">
          <button type="button" class="btn btn-primary" onclick={onOpenFile}>
            <Icon name="play" size={12} />
            Open file
          </button>
          <button type="button" class="btn btn-quiet" onclick={onOpenUrl}>
            <Icon name="link" size={13} />
            Open URL
          </button>
          <button
            type="button"
            class="btn btn-quiet"
            onclick={handleAddFolder}
            disabled={indexingFolder}
          >
            <Icon name="folder-plus" size={13} />
            {indexingFolder ? 'Indexing…' : 'Add folder'}
          </button>
        </div>
      </div>

      <!-- Search bar right above library content -->
      {#if isPosterSection}
        <div class="mt-4 mb-6 flex flex-wrap items-center justify-between gap-3">
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <div class="relative w-full max-w-[340px]">
              <Icon
                name="search"
                size={14}
                class="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-ink-3"
              />
              <input
                type="text"
                value={search}
                oninput={(e) => handleSearchInput((e.currentTarget as HTMLInputElement).value)}
                placeholder="Search titles"
                aria-label="Search library"
                class="field pl-9"
              />
            </div>
            {#if search}
              <button
                type="button"
                class="btn btn-ghost text-ink-3"
                onclick={() => handleSearchInput('')}
              >
                Clear search
              </button>
            {/if}
          </div>

          <button
            type="button"
            class="btn btn-quiet"
            onclick={onRefreshLibrary}
            disabled={syncingLibrary}
            aria-label="Refresh library"
            aria-busy={syncingLibrary}
            title="Sync watched folders for added, changed, or removed files"
          >
            <Icon name="refresh" size={13} class={syncingLibrary ? 'animate-spin' : ''} />
            {syncingLibrary ? 'Syncing…' : 'Refresh'}
          </button>
        </div>

        {#if localItems.length === 0}
          <div class="flex min-h-[380px] flex-col items-start justify-center border border-dashed border-line-strong rounded-xl bg-surface/50 px-10 py-14">
            <Mark size={36} accent class="mb-5 text-ink-2" />
            <h2 class="ts-title text-[20px] text-ink">
              {search ? `No matches for “${search}”` : 'Nothing in your library yet'}
            </h2>
            <p class="mt-2 max-w-[440px] text-[13.5px] leading-relaxed text-ink-2">
              {#if search}
                Try a different title, or clear the search filter to see all indexed videos.
              {:else}
                Drop a video file onto this window to play it right away, or add a local folder to browse everything you already have. Files stay where they are.
              {/if}
            </p>
            <div class="mt-6 flex flex-wrap items-center gap-2.5">
              {#if search}
                <button type="button" class="btn btn-quiet" onclick={() => handleSearchInput('')}>
                  Clear search
                </button>
              {:else}
                <button type="button" class="btn btn-primary h-9 px-4" onclick={onOpenFile}>
                  Open a video
                </button>
                <button type="button" class="btn btn-quiet h-9 px-4" onclick={handleAddFolder}>
                  Add a folder
                </button>
              {/if}
            </div>
          </div>
        {:else}
          <div class="grid grid-cols-2 gap-x-5 gap-y-7 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5">
            {#each localItems as item (item.id)}
              <button
                type="button"
                class="group text-left focus-visible:outline-none"
                onclick={() => onPlayMedia(item.path)}
              >
                <div
                  class="relative aspect-[2/3] w-full overflow-hidden rounded-lg border border-line transition-colors duration-150 group-hover:border-line-strong group-focus-visible:ring-2 group-focus-visible:ring-accent"
                  style={`background: linear-gradient(165deg, ${posterHue(item.title)[0]} 0%, ${posterHue(item.title)[1]} 100%);`}
                >
                  <div class="flex h-full flex-col justify-between p-4">
                    <div class="flex items-center justify-between gap-2 text-[11px] text-ink-3">
                      <span>{resolutionLabel(item.width, item.height) === '4K UHD' ? '4K' : resolutionLabel(item.width, item.height)}</span>
                      {#if item.is_hdr}
                        <span class="text-ink-2">HDR</span>
                      {/if}
                    </div>

                    <div>
                      {#if item.season != null && item.episode != null}
                        <div class="tabular mb-1 text-[11px] text-accent">
                          S{String(item.season).padStart(2, '0')}E{String(item.episode).padStart(2, '0')}
                        </div>
                      {/if}
                      <div class="line-clamp-4 text-[16px] font-medium leading-snug text-ink">
                        {item.title}
                      </div>
                    </div>
                  </div>

                  <!-- Hover play button: flat, crisp, no glow -->
                  <div class="absolute inset-0 flex items-center justify-center bg-black/35 opacity-0 transition-opacity duration-150 group-hover:opacity-100">
                    <div class="flex h-11 w-11 items-center justify-center rounded-full bg-accent text-accent-ink">
                      <Icon name="play" size={18} />
                    </div>
                  </div>

                  {#if item.duration_sec > 0 && item.resume_sec / item.duration_sec > 0.01}
                    <div class="absolute inset-x-0 bottom-0 h-[3px] bg-black/55">
                      <div
                        class="h-full bg-accent"
                        style={`width: ${Math.min(100, (item.resume_sec / item.duration_sec) * 100)}%`}
                      ></div>
                    </div>
                  {/if}
                </div>

                <div class="mt-2.5">
                  <div class="truncate text-[13px] font-medium text-ink">{item.title}</div>
                  <div class="tabular mt-0.5 flex items-center gap-1.5 text-[11.5px] text-ink-3">
                    {#if item.year}<span>{item.year}</span><span>·</span>{/if}
                    {#if item.duration_sec > 0 && item.resume_sec / item.duration_sec > 0.01}
                      <span>{formatTime(item.duration_sec - item.resume_sec)} left</span>
                    {:else}
                      <span>{formatBytes(item.size_bytes)}</span>
                    {/if}
                  </div>
                </div>
              </button>
            {/each}
          </div>
        {/if}

      {:else if section === 'history'}
        <HistoryView
          entries={historyEntries}
          {incognito}
          onReplay={onReplayHistory}
          {onHistoryChanged}
          {onToast}
        />

      {:else if section === 'folders'}
        <div class="mt-6 space-y-5">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <p class="text-[13px] text-ink-2">
              Watched folders are indexed in place. Lumen Player never moves or copies your files.
            </p>
            <div class="flex items-center gap-2">
              {#if watchedFolders.length > 0}
                <button
                  type="button"
                  class="btn btn-quiet"
                  onclick={onRefreshLibrary}
                  disabled={syncingLibrary}
                  aria-label="Refresh folders"
                  aria-busy={syncingLibrary}
                >
                  <Icon name="refresh" size={13} class={syncingLibrary ? 'animate-spin' : ''} />
                  {syncingLibrary ? 'Syncing…' : 'Refresh'}
                </button>
              {/if}
              <button type="button" class="btn btn-primary" onclick={handleAddFolder} disabled={indexingFolder}>
                <Icon name="plus" size={13} />
                {indexingFolder ? 'Indexing…' : 'Add folder'}
              </button>
            </div>
          </div>

          {#if watchedFolders.length === 0}
            <div class="rounded-xl border border-line bg-surface px-6 py-12 text-center">
              <p class="text-[13.5px] text-ink-2">No folders added yet.</p>
              <p class="mt-1 text-[12.5px] text-ink-3">
                Choose a folder of movies, shows, or home videos to list them in your library.
              </p>
            </div>
          {:else}
            <div class="divide-y divide-line border-y border-line">
              {#each watchedFolders as wf}
                <div class="flex items-center justify-between gap-4 py-3.5">
                  <div class="flex min-w-0 items-center gap-3">
                    <Icon name="folder" size={16} class="shrink-0 text-ink-3" />
                    <div class="min-w-0">
                      <div class="truncate text-[13.5px] font-medium text-ink">{wf.label}</div>
                      <div class="truncate font-mono-tech text-[11.5px] text-ink-3">{wf.path}</div>
                    </div>
                  </div>
                  <div class="flex shrink-0 items-center gap-4">
                    <span class="tabular text-[12px] text-ink-3">
                      {wf.item_count} {wf.item_count === 1 ? 'video' : 'videos'}
                    </span>
                    <button
                      type="button"
                      class="icon-btn hover:text-accent"
                      onclick={() => handleRemoveFolder(wf.path)}
                      title="Remove folder"
                      aria-label={`Remove ${wf.label}`}
                    >
                      <Icon name="trash" size={15} />
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>

      {:else if section === 'servers'}
        <div class="mt-6 space-y-6">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <p class="text-[13px] text-ink-2">
              Direct play from Jellyfin, Plex, Emby, or network shares (SMB, WebDAV, SFTP, NFS).
            </p>
            {#if !showServerForm}
              <button
                type="button"
                class="btn btn-primary"
                onclick={() => (showServerForm = true)}
              >
                <Icon name="plus" size={13} />
                Connect server
              </button>
            {/if}
          </div>

          {#if showServerForm}
            <div class="grid grid-cols-1 gap-3 rounded-xl border border-line bg-surface p-5 sm:grid-cols-2">
              <div class="space-y-1">
                <label for="srv-name" class="label">Name</label>
                <input id="srv-name" bind:value={srvName} placeholder="Home Jellyfin" class="field" />
              </div>
              <div class="space-y-1">
                <label for="srv-type" class="label">Server type</label>
                <select id="srv-type" bind:value={srvType} class="field">
                  <option value="jellyfin">Jellyfin</option>
                  <option value="plex">Plex</option>
                  <option value="emby">Emby</option>
                  <option value="smb">SMB share</option>
                  <option value="webdav">WebDAV</option>
                  <option value="sftp">SFTP</option>
                  <option value="nfs">NFS</option>
                </select>
              </div>
              <div class="space-y-1 sm:col-span-2">
                <label for="srv-url" class="label">Address</label>
                <input
                  id="srv-url"
                  bind:value={srvUrl}
                  placeholder="http://nas.local:8096"
                  class="field font-mono-tech"
                />
              </div>
              <div class="space-y-1">
                <label for="srv-user" class="label">Username (optional)</label>
                <input id="srv-user" bind:value={srvUser} placeholder="Username" class="field" />
              </div>
              <div class="space-y-1">
                <label for="srv-token" class="label">API key or password</label>
                <input id="srv-token" bind:value={srvToken} type="password" placeholder="••••••••" class="field" />
              </div>
              <div class="flex justify-end gap-2 pt-2 sm:col-span-2">
                <button type="button" class="btn btn-quiet" onclick={() => (showServerForm = false)}>Cancel</button>
                <button type="button" class="btn btn-primary" onclick={saveServer}>Save server</button>
              </div>
            </div>
          {/if}

          {#if mediaServers.length === 0}
            <div class="rounded-xl border border-line bg-surface px-6 py-12 text-center">
              <p class="text-[13.5px] text-ink-2">No servers connected.</p>
              <p class="mt-1 text-[12.5px] text-ink-3">
                Add a media server or NAS share to stream files without transcoding.
              </p>
            </div>
          {:else}
            <div class="divide-y divide-line border-y border-line">
              {#each mediaServers as srv}
                <div class="flex flex-wrap items-center justify-between gap-4 py-4">
                  <div class="flex min-w-0 items-center gap-3">
                    <Icon name="server" size={16} class={activeServer?.id === srv.id ? 'text-accent' : 'text-ink-3'} />
                    <div class="min-w-0">
                      <div class="flex items-center gap-2">
                        <span class="truncate text-[13.5px] font-medium text-ink">{srv.name}</span>
                        <span class="text-[11.5px] text-ink-3 capitalize">{srv.server_type}</span>
                      </div>
                      <div class="truncate font-mono-tech text-[11.5px] text-ink-3">{srv.base_url}</div>
                    </div>
                  </div>
                  <div class="flex items-center gap-2">
                    {#if srv.server_type === 'jellyfin' || srv.server_type === 'emby' || srv.server_type === 'plex'}
                      <button
                        type="button"
                        class="btn btn-quiet"
                        onclick={() => openServerBrowser(srv, '')}
                      >
                        Browse
                      </button>
                      <button
                        type="button"
                        class="btn btn-ghost"
                        onclick={() => testServerConn(srv)}
                        disabled={testingServerId === srv.id}
                      >
                        {testingServerId === srv.id ? 'Testing…' : 'Test'}
                      </button>
                    {/if}
                    <button
                      type="button"
                      class="icon-btn hover:text-accent"
                      onclick={() => removeServer(srv.id)}
                      title="Remove server"
                      aria-label={`Remove ${srv.name}`}
                    >
                      <Icon name="trash" size={15} />
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}

          {#if activeServer}
            <div class="space-y-4 pt-2">
              <div class="flex flex-wrap items-center justify-between gap-3">
                <h2 class="ts-title text-[17px] text-ink">{activeServer.name}</h2>
                <form
                  class="flex items-center gap-2"
                  onsubmit={(e) => {
                    e.preventDefault();
                    if (activeServer) openServerBrowser(activeServer, remoteSearch);
                  }}
                >
                  <input
                    bind:value={remoteSearch}
                    placeholder="Search server"
                    class="field w-[220px]"
                  />
                  <button type="submit" class="btn btn-quiet">Search</button>
                </form>
              </div>

              {#if remoteBusy}
                <div class="py-12 text-center text-[13px] text-ink-3">Loading from {activeServer.name}…</div>
              {:else if remoteItems.length === 0}
                <div class="rounded-xl border border-line bg-surface py-10 text-center text-[13px] text-ink-3">
                  No playable items returned. Check the server address and API key.
                </div>
              {:else}
                <div class="grid grid-cols-2 gap-x-5 gap-y-7 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5">
                  {#each remoteItems as rit (rit.id)}
                    <button
                      type="button"
                      class="group text-left focus-visible:outline-none"
                      onclick={() => activeServer && onPlayRemote(activeServer.id, rit)}
                    >
                      <div class="relative aspect-[2/3] overflow-hidden rounded-lg border border-line bg-raised transition-colors group-hover:border-line-strong">
                        {#if rit.poster_url}
                          <img src={rit.poster_url} alt={rit.title} class="h-full w-full object-cover" loading="lazy" />
                        {:else}
                          <div class="flex h-full items-end p-4 text-[15px] font-medium leading-snug text-ink">
                            {rit.title}
                          </div>
                        {/if}
                        <div class="absolute inset-0 flex items-center justify-center bg-black/35 opacity-0 transition-opacity group-hover:opacity-100">
                          <div class="flex h-11 w-11 items-center justify-center rounded-full bg-accent text-accent-ink">
                            <Icon name="play" size={18} />
                          </div>
                        </div>
                        {#if rit.duration_sec > 0 && rit.resume_sec > 5}
                          <div class="absolute inset-x-0 bottom-0 h-[3px] bg-black/60">
                            <div
                              class="h-full bg-accent"
                              style={`width: ${Math.min(100, (rit.resume_sec / rit.duration_sec) * 100)}%`}
                            ></div>
                          </div>
                        {/if}
                      </div>
                      <div class="mt-2 truncate text-[13px] font-medium text-ink">{rit.title}</div>
                      <div class="tabular mt-0.5 truncate text-[11.5px] text-ink-3">
                        {#if rit.series_name}{rit.series_name} · {/if}
                        {#if rit.season != null && rit.episode != null}
                          S{String(rit.season).padStart(2, '0')}E{String(rit.episode).padStart(2, '0')} ·
                        {/if}
                        {resolutionLabel(rit.width, rit.height) === '4K UHD'
                          ? '4K'
                          : resolutionLabel(rit.width, rit.height) || rit.year || rit.container.toUpperCase()}
                      </div>
                    </button>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        </div>

      {:else if section === 'cast'}
        <div class="mt-6 grid grid-cols-1 gap-8 lg:grid-cols-3">
          <div class="space-y-6 lg:col-span-2">
            <div class="flex flex-wrap items-center justify-between gap-3">
              <p class="text-[13px] text-ink-2">
                Stream to AirPlay 2, Chromecast, and DLNA TVs on the same Wi-Fi.
              </p>
              <button
                type="button"
                class="btn btn-primary"
                onclick={scanCast}
                disabled={scanningCast}
              >
                <Icon name="refresh" size={13} class={scanningCast ? 'animate-spin' : ''} />
                {scanningCast ? 'Scanning…' : 'Scan network'}
              </button>
            </div>

            {#if castDevices.length > 0}
              <div class="divide-y divide-line border-y border-line">
                {#each castDevices as dev}
                  <div class="flex items-center justify-between gap-4 py-3.5">
                    <div>
                      <div class="text-[13.5px] font-medium text-ink">{dev.name}</div>
                      <div class="font-mono-tech text-[11.5px] text-ink-3">{dev.address}</div>
                    </div>
                    <span class="text-[12px] text-ink-2 capitalize">{dev.protocol}</span>
                  </div>
                {/each}
              </div>
            {:else}
              <div class="rounded-xl border border-line bg-surface px-5 py-6 text-[13px] text-ink-3">
                No TVs discovered yet. Run a scan while your TV is powered on.
              </div>
            {/if}

            <div class="space-y-2">
              <div class="label">TV compatibility profiles</div>
              <div class="divide-y divide-line border-y border-line">
                {#each castProfiles as prof}
                  <div class="grid grid-cols-[minmax(0,1fr)_auto] gap-x-6 gap-y-0.5 py-3">
                    <span class="text-[13px] font-medium text-ink">{prof.name}</span>
                    <span class="font-mono-tech text-[11.5px] text-ink-3">{prof.container}</span>
                    <p class="col-span-2 text-[12px] text-ink-3">{prof.notes}</p>
                  </div>
                {/each}
              </div>
            </div>
          </div>

          <div class="flex h-fit flex-col items-center gap-3 rounded-xl border border-line bg-surface p-6 text-center">
            <div class="text-[13.5px] font-medium text-ink">Phone remote</div>
            {#if castServer}
              <div class="rounded-lg bg-white p-2.5">
                {@html castServer.qr_svg}
              </div>
              <div class="select-all font-mono-tech text-[12px] text-ink-2">{castServer.url}</div>
              <p class="text-[12px] leading-relaxed text-ink-3">
                Scan with your phone on the same Wi-Fi to play, pause, seek, and skip intros. No app needed.
              </p>
            {:else if !api.isTauriRuntime()}
              <div class="py-10 text-[12.5px] text-ink-3">Available in the macOS desktop app.</div>
            {:else}
              <div class="py-10 text-[12.5px] text-ink-3">Starting local remote server…</div>
            {/if}
          </div>
        </div>

      {:else if section === 'ai'}
        <div class="mt-6 space-y-6">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <p class="text-[13px] text-ink-2">
              Offline Whisper transcription and local subtitle translation. Nothing leaves your Mac.
            </p>
            <button
              type="button"
              class="btn btn-quiet"
              onclick={extractWhisperWav}
              disabled={extractingWav}
            >
              {extractingWav ? 'Extracting…' : 'Extract audio from current video'}
            </button>
          </div>

          {#if aiStatus}
            <div class="divide-y divide-line border-y border-line">
              {#each [
                { label: 'ffmpeg', ok: aiStatus.ffmpeg_available },
                { label: 'yt-dlp', ok: aiStatus.ytdlp_available },
                { label: 'whisper-cli', ok: aiStatus.whisper_cli_available },
                { label: 'llama-cli', ok: aiStatus.llama_cli_available },
              ] as tool}
                <div class="flex items-center justify-between py-2.5 text-[13px]">
                  <span class="font-mono-tech text-[12px] text-ink">{tool.label}</span>
                  <span class={tool.ok ? 'text-ink' : 'text-ink-3'}>
                    {tool.ok ? 'Installed' : 'Not installed'}
                  </span>
                </div>
              {/each}
            </div>

            <div class="space-y-2">
              <div class="label">Models</div>
              <div class="divide-y divide-line border-y border-line">
                {#each aiStatus.models as model}
                  <div class="flex flex-wrap items-baseline justify-between gap-3 py-3.5">
                    <div class="min-w-0 max-w-[560px]">
                      <div class="flex items-center gap-2">
                        <span class="text-[13.5px] font-medium text-ink">{model.name}</span>
                        {#if model.recommended}
                          <span class="text-[11.5px] text-accent">Recommended</span>
                        {/if}
                      </div>
                      <p class="mt-0.5 text-[12.5px] text-ink-3">{model.description}</p>
                    </div>
                    <div class="tabular flex shrink-0 items-center gap-4 text-[12px]">
                      <span class="text-ink-3">{model.size_mb} MB · {model.min_ram_gb} GB+</span>
                      <span class={model.installed ? 'text-ink font-medium' : model.blocked_by_ram ? 'text-accent' : 'text-ink-3'}>
                        {model.installed ? 'Installed' : model.blocked_by_ram ? 'Needs more memory' : 'Available'}
                      </span>
                    </div>
                  </div>
                {/each}
              </div>
              <p class="pt-1 font-mono-tech text-[11.5px] text-ink-4">Folder: {aiStatus.models_dir}</p>
            </div>
          {/if}
        </div>

      {:else if section === 'settings'}
        <div class="mt-6 max-w-[680px] space-y-8">
          {#if capabilities}
            <section class="space-y-2">
              <h2 class="text-[14px] font-semibold text-ink">System</h2>
              <div class="divide-y divide-line border-y border-line text-[13px]">
                <div class="flex justify-between py-2.5">
                  <span class="text-ink-2">macOS version</span>
                  <span class="tabular text-ink">{capabilities.os_version}</span>
                </div>
                <div class="flex justify-between py-2.5">
                  <span class="text-ink-2">Glass controls</span>
                  <span class="text-ink">{capabilities.native_liquid_glass ? 'Native macOS 26+' : 'Standard blur'}</span>
                </div>
                <div class="flex justify-between py-2.5">
                  <span class="text-ink-2">Display refresh</span>
                  <span class="tabular text-ink">{capabilities.display_refresh_hz} Hz</span>
                </div>
                <div class="flex justify-between py-2.5">
                  <span class="text-ink-2">Audio device</span>
                  <span class="text-ink">{capabilities.audio_device_name}</span>
                </div>
                <div class="flex justify-between py-2.5">
                  <span class="text-ink-2">Audio format</span>
                  <span class="font-mono-tech text-[12px] text-ink">{capabilities.recommended_audio_fourcc}</span>
                </div>
                <div class="flex justify-between py-2.5">
                  <span class="text-ink-2">Hardware decode</span>
                  <span class="text-ink">
                    HEVC {capabilities.vt_hevc ? 'yes' : 'no'} · AV1 {capabilities.vt_av1 ? 'yes' : 'software'}
                  </span>
                </div>
                <div class="flex justify-between py-2.5">
                  <span class="text-ink-2">AI memory budget</span>
                  <span class="text-ink">{capabilities.max_recommended_ai_tier}</span>
                </div>
              </div>
            </section>
          {/if}

          <section class="space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-3">
              <h2 class="text-[14px] font-semibold text-ink">Keyboard shortcuts</h2>
              <div class="flex items-center gap-1 rounded-lg border border-line bg-surface p-0.5 text-[11.5px]">
                {#each (['lumen', 'iina', 'mpv', 'vlc'] as ShortcutPreset[]) as preset}
                  <button
                    type="button"
                    class="rounded-md px-2.5 py-1 font-medium transition-colors {shortcutPreset === preset
                      ? 'bg-accent text-accent-ink'
                      : 'text-ink-2 hover:text-ink'}"
                    onclick={() => onShortcutPresetChange(preset)}
                  >
                    {preset === 'vlc' ? 'VLC' : preset === 'iina' ? 'IINA' : preset === 'mpv' ? 'mpv' : 'Lumen Player'}
                  </button>
                {/each}
              </div>
            </div>
            <div class="grid grid-cols-1 gap-x-10 border-y border-line sm:grid-cols-2">
              {#each [
                ['Space', 'Play or pause'],
                ['← / →', shortcutPreset === 'vlc' ? 'Seek 10 seconds' : 'Seek 5 seconds'],
                ['⇧ + ← / →', shortcutPreset === 'vlc' ? 'Seek 3 seconds' : 'Seek 1 second'],
                [shortcutPreset === 'mpv' || shortcutPreset === 'iina' ? ', / . or ⌥ + ← / →' : '⌥ + ← / →', 'Step one frame'],
                ['↑ / ↓', 'Volume'],
                ['M', 'Mute'],
                ['[ / ]', 'Speed'],
                ['Z / X', 'Subtitle timing'],
                ['A / B / C', 'Loop A, B, or clear'],
                ['F', 'Full screen'],
                ['G', 'Cycle audio language'],
                ['R', 'Reset aspect & zoom'],
                ['S', 'Save frame'],
                ['⌘O', 'Open file'],
                ['⌘U', 'Open URL'],
                ['⌘L', 'Toggle library'],
                ['⌘Y', 'Watch history'],
                ['⌘K', 'Commands'],
                ['⌘⇧P', 'Mini-player'],
                ['⌘⇧I', 'Pause history'],
              ] as [k, desc]}
                <div class="flex items-center justify-between border-b border-line py-2 text-[12.5px]">
                  <span class="text-ink-2">{desc}</span>
                  <kbd class="rounded bg-raised px-1.5 py-0.5 text-[11px] text-ink">{k}</kbd>
                </div>
              {/each}
            </div>
          </section>

          <section class="space-y-3">
            <h2 class="text-[14px] font-semibold text-ink">Mouse & trackpad gestures</h2>
            <div class="divide-y divide-line border-y border-line">
              {#each [
                {
                  key: 'scrollVolumeBrightness',
                  title: 'Two-finger scroll volume',
                  desc: 'Scroll vertically anywhere on the video to adjust volume (down to raise, up to lower)',
                },
                {
                  key: 'scrollSeek',
                  title: 'Two-finger horizontal scroll seeking',
                  desc: 'Swipe right to left to seek forward, left to right to seek back',
                },
                {
                  key: 'dragSeekAndLevels',
                  title: 'Click-and-drag gestures',
                  desc: 'Drag horizontally to seek (right to left forward) or vertically to adjust volume (down to raise)',
                },
                {
                  key: 'pinchZoom',
                  title: 'Trackpad pinch-to-zoom',
                  desc: 'Pinch in or out to scale the video without magnifying controls',
                },
                {
                  key: 'holdSpeedBoost',
                  title: 'Press-and-hold for 2× speed',
                  desc: 'Hold left mouse button on the video to temporarily play at 2×',
                },
                {
                  key: 'invertScrollSeek',
                  title: 'Invert horizontal scroll seek',
                  desc: 'Flip direction of two-finger horizontal seeking',
                },
              ] as g}
                <div class="flex items-center justify-between gap-4 py-2.5">
                  <div>
                    <div class="text-[13px] font-medium text-ink">{g.title}</div>
                    <div class="text-[11.5px] text-ink-3">{g.desc}</div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={gestureConfig[g.key as keyof GestureConfig]}
                    aria-label={g.title}
                    class="switch"
                    onclick={() =>
                      onGestureConfigChange({
                        ...gestureConfig,
                        [g.key]: !gestureConfig[g.key as keyof GestureConfig],
                      })}
                  ></button>
                </div>
              {/each}
            </div>
          </section>

          <section class="space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 class="text-[14px] font-semibold text-ink">Diagnostics</h2>
                <p class="mt-0.5 text-[12px] text-ink-3">
                  Save a local, redacted JSON report of hardware decode, audio FourCC, and active playback.
                </p>
              </div>
              <button
                type="button"
                class="btn btn-quiet"
                onclick={handleExportDiagnostics}
                disabled={exportingDiag}
              >
                {exportingDiag ? 'Exporting…' : 'Export report'}
              </button>
            </div>
          </section>

          <section class="space-y-1.5 text-[12.5px] leading-relaxed text-ink-3">
            <h2 class="text-[14px] font-semibold text-ink">About</h2>
            <p>
              Lumen Player is free software under the GNU GPLv3 license with no telemetry or paid tiers. Built with libmpv, FFmpeg, libplacebo, MoltenVK, libdovi, Tauri, and Svelte.
            </p>
          </section>
        </div>
      {/if}
    </div>
  </main>
</div>
