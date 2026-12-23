# Merge Continue & History Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Merge the redundant `Continue` and `History` sidebar views into a single unified `History` page that shows a compact **Continue watching** strip above the full chronological watch log — covering local watched-folder files, ad-hoc opened files, Jellyfin/Plex/Emby items, and stream URLs in one place.

**Architecture:** Remove `'continue'` from `HubSection` and the `LibraryHub.svelte` navigation/query branches while preserving `History` (`id: 'history'`, `icon: 'clock'`, `⌘Y`). Enhance `HistoryView.svelte` with a derived `continueEntries` strip (up to 4 resumable, non-blocked items) rendered when `filter === 'all' && !search.trim()`, backed by the existing `watch_history` SQLite table via `localEntries`. Keep `query_library("continue")` in `lumen-core` untouched in this change to minimize backend diff and preserve existing Rust unit tests; track backend cleanup as an explicit optional follow-up.

**Tech Stack:** Svelte 5 (runes), TypeScript, Tailwind CSS v4, Lucide icons (`@lucide/svelte`), Tauri v2, Rust (`lumen-core` / SQLite WAL — unchanged in core tasks).

## Global Constraints

- **Design tokens:** Use the flat graphite palette (`bg-ground`, `bg-surface`, `bg-raised`, `border-line`, `border-line-strong`, `divide-line`, `text-ink`, `text-ink-2`, `text-ink-3`, `text-accent`, `bg-accent`, `text-accent-ink`) and `posterHue()` inside `LibraryHub.svelte` and `HistoryView.svelte`. Never use glass (`.chrome`/`.chrome-solid`) inside the workspace.
- **No regressions to `⌘Y` or Command Palette:** Keep `hubSection = 'history'`, shortcut `⌘Y`, and Command Palette label `Open watch history` unchanged.
- **No data loss / no blocking dialogs:** Preserve the full chronological log below the Continue strip so `Today` never hides recently paused items; keep inline two-step `Clear history` confirmation.
- **Scope discipline:** Zero changes to Rust SQLite schema, IPC contracts, or Tauri commands in Tasks 1–3. Optional backend dead-code cleanup is isolated in Task 4.
- **Repo note:** This workspace is not currently a git repository, so commit steps are optional until `git init` is run.

---

## Verified Current State & Why Merge

| Dimension | Old `Continue` (`section === 'continue'`) | Existing `History` (`section === 'history'`) |
|---|---|---|
| Data source | `library_items WHERE resume_sec > 5.0 AND watched = 0` | `watch_history` (all played sources) |
| Watched-folder local files | Included | Included |
| Ad-hoc local files (Open file / drag-drop / Finder) | **Missing** | Included |
| Remote server items (Jellyfin / Plex / Emby) | **Missing** | Included (Keychain re-hydrated) |
| Stream URLs | **Missing** | Included (secret-redacted) |
| In-progress filter | Always on | `In progress` tab (`watched = 0 AND position_sec >= 5.0`) |
| Visual presentation | 2:3 poster grid with hover play + progress bar | Date-grouped timeline (`Today`, `Yesterday`, `This week`, `Earlier`) |
| Management actions | None (click to play only) | Search, filter tabs, `Start over`, `Mark watched`, `Remove`, `Clear history` |
| Cloud/missing/reauth badges | None | `File missing`, `Cloud only`, `Re-open URL` |

**Conclusion:** `History` is already a strict data superset of `Continue`. Merging eliminates a confusing duplicate sidebar entry and fixes `Continue`'s blind spots for ad-hoc files, NAS/media servers, and streams.

## File Structure

- **Modify:** `src/lib/types.ts` — Remove `'continue'` from the `HubSection` union type.
- **Modify:** `src/components/LibraryHub.svelte` — Remove the `Continue` sidebar item, `sectionTitles.continue`, and `'continue'` from `handleSearchInput`, `switchCategory`, and `isPosterSection`. Keep `History` at the top of the `Library` nav group.
- **Modify:** `src/components/HistoryView.svelte` — Import `posterHue` from `../lib/format`, derive `continueEntries` (top 4 resumable, non-blocked items), and render a compact **Continue watching** card strip above the date-grouped timeline when `filter === 'all' && !search.trim()`.
- **Optional Modify (Task 4):** `src-tauri/crates/lumen-core/src/db.rs` — Leave untouched for minimal risk, or remove the unused `"continue"` arm in `query_library` and its assertion in tests once the merged UI is verified.

---

### Task 1: Remove `'continue'` Route from Types & Library Navigation

**Files:**
- Modify: `src/lib/types.ts:377-389`
- Modify: `src/components/LibraryHub.svelte:124-160`
- Modify: `src/components/LibraryHub.svelte:198-217`
- Modify: `src/components/LibraryHub.svelte:334-345`

**Interfaces:**
- Produces: `HubSection` without `'continue'`. `App.svelte` already initializes `hubSection = $state<HubSection>('all')` (`src/App.svelte:139`) and maps `⌘Y` to `'history'` (`src/App.svelte:1155`, `src/App.svelte:1209`), so no edits to `src/App.svelte` are required.

- [ ] **Step 1: Remove `'continue'` from `HubSection` in `src/lib/types.ts`**

Replace:
```ts
export type HubSection =
  | 'continue'
  | 'history'
  | 'all'
  | 'movie'
  | 'series'
  | 'anime'
  | 'home'
  | 'folders'
  | 'servers'
  | 'cast'
  | 'ai'
  | 'settings';
```

With:
```ts
export type HubSection =
  | 'history'
  | 'all'
  | 'movie'
  | 'series'
  | 'anime'
  | 'home'
  | 'folders'
  | 'servers'
  | 'cast'
  | 'ai'
  | 'settings';
```

- [ ] **Step 2: Remove `Continue` nav entry and references in `src/components/LibraryHub.svelte`**

1. In `navGroups` (`src/components/LibraryHub.svelte:121-133`), remove line 125 (`continue`):
```ts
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
```

2. In `sectionTitles` (`src/components/LibraryHub.svelte:146-159`), remove line 147 (`continue: 'Continue watching',`).

3. In `handleSearchInput` (`src/components/LibraryHub.svelte:198-208`), remove `'continue'`:
```ts
      const cat = ['all', 'movie', 'series', 'anime', 'home'].includes(section)
        ? section
        : 'all';
```

4. In `switchCategory` (`src/components/LibraryHub.svelte:210-217`), remove `'continue'`:
```ts
  async function switchCategory(s: HubSection) {
    onSelectSection(s);
    if (api.isTauriRuntime() && ['all', 'movie', 'series', 'anime', 'home'].includes(s)) {
      localItems = await api.queryLibrary(s, search);
    } else if (s === 'history') {
      onHistoryChanged();
    }
  }
```

5. In `isPosterSection` (`src/components/LibraryHub.svelte:334-336`), remove `'continue'`:
```ts
  const isPosterSection = $derived(
    ['all', 'movie', 'series', 'anime', 'home'].includes(section)
  );
```

- [ ] **Step 3: Type-check to confirm zero dangling `'continue'` references**

Run: `pnpm check`
Expected: PASS with 0 TypeScript / Svelte errors.

- [ ] **Step 4: Optional commit (if git is initialized)**

```bash
git add src/lib/types.ts src/components/LibraryHub.svelte
git commit -m "refactor(hub): remove duplicate Continue nav route in favor of History"
```

---

### Task 2: Add "Continue watching" Strip to `HistoryView.svelte`

**Files:**
- Modify: `src/components/HistoryView.svelte:4-11`
- Modify: `src/components/HistoryView.svelte:170-188`
- Modify: `src/components/HistoryView.svelte:274-282`

**Interfaces:**
- Consumes: `localEntries`, `filter`, `search`, `isResumable(entry)`, `isBlocked(entry)`, `sourceIcon(entry)`, `onReplay(entry, startOver)`, `posterHue(seed)`, `formatTime(seconds)`, `resolutionLabel(w, h)`.
- Behavior:
  - Shown **only** when `filter === 'all' && !search.trim()` and `continueEntries.length > 0`.
  - Shows up to 4 most-recently-played resumable, non-blocked items (`!entry.watched && entry.position_sec >= 5 && entry.duration_sec > 0 && entry.availability !== 'missing' && !entry.needs_reauth`).
  - Clicking a card resumes from `position_sec` via `onReplay(entry, false)`.
  - Clicking the hover `Start over` icon button replays from `0` via `onReplay(entry, true)`.
  - When user clicks the `In progress` filter tab (or types in search), the strip collapses so the filtered timeline takes full focus without duplication.
  - Items in the strip remain in the chronological timeline below so date groups (`Today`, `Yesterday`, etc.) remain complete and auditable.

- [ ] **Step 1: Import `posterHue` in `src/components/HistoryView.svelte`**

Update the import block (`src/components/HistoryView.svelte:4-10`):
```ts
  import {
    formatRelativeTime,
    formatTime,
    historyDateGroup,
    posterHue,
    resolutionLabel,
    type HistoryDateGroup,
  } from '../lib/format';
```

- [ ] **Step 2: Derive `continueEntries` in `src/components/HistoryView.svelte`**

Add directly after `groupedEntries` (around line 187):
```ts
  const showContinueStrip = $derived(filter === 'all' && !search.trim());

  const continueEntries = $derived.by(() => {
    if (!showContinueStrip) return [];
    return localEntries.filter((e) => isResumable(e) && !isBlocked(e)).slice(0, 4);
  });
```

- [ ] **Step 3: Render the compact "Continue watching" strip above the date-grouped timeline**

Inside the `{:else}` branch (`src/components/HistoryView.svelte:274-277`), wrap with the strip right before `{#each groupedEntries as group (group.label)}`:
```svelte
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
                  class="w-full text-left focus-visible:outline-none"
                  onclick={() => onReplay(entry, false)}
                >
                  <div
                    class="relative aspect-video w-full overflow-hidden rounded-lg border border-line transition-colors duration-150 group-hover:border-line-strong group-focus-visible:ring-2 group-focus-visible:ring-accent"
                    style={`background: linear-gradient(165deg, ${posterHue(entry.title)[0]} 0%, ${posterHue(entry.title)[1]} 100%);`}
                  >
                    <div class="flex h-full flex-col justify-between p-3">
                      <div class="flex items-center justify-between gap-2 text-[11px] text-ink-3">
                        <Icon name={sourceIcon(entry)} size={13} class="text-ink-3" />
                        <span class="tabular transition-opacity duration-100 group-hover:opacity-0 group-focus-within:opacity-0">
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
                  class="icon-btn absolute right-2 top-2 h-6 w-6 bg-ground/75 opacity-0 transition-opacity duration-100 hover:text-ink group-hover:opacity-100 group-focus-within:opacity-100"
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
```

- [ ] **Step 4: Run type-check and production frontend build**

Run: `pnpm check && pnpm build`
Expected: Both PASS with 0 errors.

- [ ] **Step 5: Optional commit (if git is initialized)**

```bash
git add src/components/HistoryView.svelte
git commit -m "feat(history): add Continue watching strip above chronological timeline"
```

---

### Task 3: End-to-End Verification Checklist

**Files:** None (runtime verification only)

- [ ] **Step 1: Verify no stale `'continue'` UI references remain**

Run: `grep -rnI "'continue'" src/`
Expected: No output (0 matches).

- [ ] **Step 2: Run automated frontend checks**

Run: `pnpm check && pnpm build`
Expected: Both exit 0.

- [ ] **Step 3: Manual UI smoke test (`pnpm tauri dev` or `pnpm dev`)**

Verify each scenario:
1. Sidebar displays a single `History` item (no `Continue` item above it); `All media` sits directly below `History`.
2. Pressing `⌘Y` or selecting `Open watch history` in `⌘K` opens the unified `History` page.
3. With 1+ in-progress, non-blocked items (test at least one ad-hoc local file or remote/stream item in addition to a library file), the **Continue watching** strip appears above `Today` with up to 4 16:9 cards, progress bars, and `time left`.
4. Clicking a Continue card resumes from the saved position; clicking its corner rewind button starts from `00:00`.
5. Clicking `View all in progress` or the `In progress` segmented tab hides the Continue strip and filters the timeline cleanly.
6. Typing in `Search history` hides the Continue strip and filters matching rows; clearing search restores the strip.
7. Marking a resumable item as watched or removing it immediately removes it from both the Continue strip and the timeline below.
8. Clearing history (inline two-step confirmation) clears both the strip and timeline and shows the empty state.
9. Missing local files and `Re-open URL` items do **not** appear in the Continue strip (only in the timeline with their warning badge).

---

### Task 4 (Optional Follow-Up): Remove Unused `"continue"` Branch in Rust Backend

> Only run if you want zero dead backend code after Tasks 1–3 are verified. Leaving it in place has zero runtime cost and preserves backwards compatibility for any external caller of `query_library`.

**Files:**
- Modify: `src-tauri/crates/lumen-core/src/db.rs:536,549-557,577,1128`

- [ ] **Step 1: Check callers before removing**

Run: `grep -rnI '"continue"' src-tauri/ src/`
Expected: Only the 3 matches in `src-tauri/crates/lumen-core/src/db.rs`.

- [ ] **Step 2: Remove the `"continue"` SQL branches and test assertion**

1. Line 536: change
   `AND (?2 = 'all' OR (?2 = 'continue' AND li.resume_sec > 5.0 AND li.watched = 0) OR li.category = ?2)`
   to
   `AND (?2 = 'all' OR li.category = ?2)`
2. Remove the `"continue" => ...` match arm at lines 549–557.
3. Line 577: change `if cat == "continue" || cat == "all"` to `if cat == "all"`.
4. Remove lines 1128–1129 (`let cont = db.query_library(Some("continue"), ...)`).

- [ ] **Step 3: Run Rust unit tests for `lumen-core`**

Run: `cargo test --manifest-path src-tauri/Cargo.toml -p lumen-core`
Expected: PASS.
