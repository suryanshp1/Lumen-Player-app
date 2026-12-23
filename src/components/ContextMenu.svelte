<script lang="ts">
  import Icon from './Icon.svelte';

  export interface ContextMenuItem {
    id: string;
    label?: string;
    meta?: string;
    icon?: string;
    shortcut?: string;
    checked?: boolean;
    disabled?: boolean;
    separator?: boolean;
    children?: ContextMenuItem[];
    action?: () => void;
  }

  interface Props {
    x: number;
    y: number;
    items: ContextMenuItem[];
    onClose: () => void;
  }

  let { x, y, items, onClose }: Props = $props();

  let menuEl = $state<HTMLDivElement | null>(null);
  let menuW = $state(236);
  let menuH = $state(320);
  let activeIndex = $state(-1);
  let openSubId = $state<string | null>(null);
  let subOffsetTop = $state(0);

  const clampedPos = $derived.by(() => {
    const margin = 8;
    const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const vh = typeof window !== 'undefined' ? window.innerHeight : 760;
    const left = Math.max(margin, Math.min(x, vw - menuW - margin));
    const top = Math.max(margin, Math.min(y, vh - menuH - margin));
    return { left, top };
  });

  const flipSubLeft = $derived.by(() => {
    const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
    return clampedPos.left + menuW + 240 > vw - 8;
  });

  const openSubItem = $derived(
    openSubId ? (items.find((i) => i.id === openSubId && i.children?.length) ?? null) : null
  );

  const subTop = $derived.by(() => {
    if (!openSubItem?.children) return 0;
    const vh = typeof window !== 'undefined' ? window.innerHeight : 760;
    const estH = Math.min(340, openSubItem.children.length * 30 + 12);
    const desired = clampedPos.top + subOffsetTop;
    const clamped = Math.max(8, Math.min(desired, vh - estH - 8));
    return clamped - clampedPos.top;
  });

  function isSelectable(item: ContextMenuItem): boolean {
    return !item.separator && !item.disabled;
  }

  function moveActive(dir: 1 | -1) {
    if (items.length === 0) return;
    let idx = activeIndex;
    for (let step = 0; step < items.length; step++) {
      idx = (idx + dir + items.length) % items.length;
      if (isSelectable(items[idx])) {
        activeIndex = idx;
        return;
      }
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (openSubId) openSubId = null;
      else onClose();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      moveActive(1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      moveActive(-1);
    } else if (e.key === 'ArrowRight' && activeIndex >= 0) {
      const it = items[activeIndex];
      if (it?.children?.length && !it.disabled) {
        e.preventDefault();
        openSubId = it.id;
      }
    } else if (e.key === 'ArrowLeft' && openSubId) {
      e.preventDefault();
      openSubId = null;
    } else if (e.key === 'Enter' && activeIndex >= 0) {
      const it = items[activeIndex];
      if (it && isSelectable(it)) {
        e.preventDefault();
        if (it.children?.length) {
          openSubId = it.id;
        } else {
          it.action?.();
          onClose();
        }
      }
    }
  }

  function handleWindowPointerDown(e: PointerEvent) {
    if (menuEl && !menuEl.contains(e.target as Node)) {
      onClose();
    }
  }

  function activateItem(item: ContextMenuItem, e: MouseEvent) {
    e.stopPropagation();
    if (item.disabled || item.separator) return;
    if (item.children?.length) {
      const btn = e.currentTarget as HTMLElement;
      subOffsetTop = btn.offsetTop;
      openSubId = openSubId === item.id ? null : item.id;
      return;
    }
    item.action?.();
    onClose();
  }

  function hoverItem(item: ContextMenuItem, index: number, e: MouseEvent) {
    activeIndex = index;
    if (item.children?.length && !item.disabled) {
      const btn = e.currentTarget as HTMLElement;
      subOffsetTop = btn.offsetTop;
      openSubId = item.id;
    } else if (!item.separator) {
      openSubId = null;
    }
  }
</script>

<svelte:window
  onkeydown={handleWindowKeydown}
  onpointerdown={handleWindowPointerDown}
  onblur={onClose}
  onresize={onClose}
/>

<div
  bind:this={menuEl}
  bind:offsetWidth={menuW}
  bind:offsetHeight={menuH}
  role="menu"
  tabindex="-1"
  aria-label="Video actions"
  class="chrome-solid fixed z-[72] min-w-[232px] rounded-xl p-1 text-[12.5px] text-ink"
  style={`left: ${clampedPos.left}px; top: ${clampedPos.top}px;`}
  oncontextmenu={(e) => e.preventDefault()}
>
  {#each items as item, idx (item.id)}
    {#if item.separator}
      <div class="my-1 border-t border-line"></div>
    {:else}
      <button
        type="button"
        role="menuitem"
        disabled={item.disabled}
        class={`flex w-full items-center justify-between gap-3 rounded-lg px-2.5 py-1.5 text-left transition-colors ${
          item.disabled
            ? 'opacity-40'
            : activeIndex === idx || openSubId === item.id
              ? 'bg-white/10 text-ink'
              : 'text-ink-2 hover:bg-white/10 hover:text-ink'
        }`}
        onmouseenter={(e) => hoverItem(item, idx, e)}
        onclick={(e) => activateItem(item, e)}
      >
        <span class="flex min-w-0 items-center gap-2">
          <span class="flex w-4 shrink-0 items-center justify-center text-ink-3">
            {#if item.checked}
              <Icon name="check" size={13} class="text-accent" />
            {:else if item.icon}
              <Icon name={item.icon} size={13} />
            {/if}
          </span>
          <span class="truncate">{item.label}</span>
        </span>
        <span class="flex shrink-0 items-center gap-1.5">
          {#if item.meta}
            <span class="font-mono-tech text-[10.5px] text-ink-3">{item.meta}</span>
          {/if}
          {#if item.shortcut}
            <kbd class="rounded bg-white/8 px-1.5 py-0.5 text-[10px] text-ink-3">{item.shortcut}</kbd>
          {/if}
          {#if item.children?.length}
            <Icon name="chevron" size={13} class="text-ink-3" />
          {/if}
        </span>
      </button>
    {/if}
  {/each}

  {#if openSubItem?.children}
    <div
      role="menu"
      class={`chrome-solid absolute z-[73] max-h-[340px] w-[240px] overflow-y-auto rounded-xl p-1 ${
        flipSubLeft ? 'right-full mr-1' : 'left-full ml-1'
      }`}
      style={`top: ${subTop}px;`}
    >
      {#each openSubItem.children as sub (sub.id)}
        {#if sub.separator}
          <div class="my-1 border-t border-line"></div>
        {:else}
          <button
            type="button"
            role="menuitem"
            disabled={sub.disabled}
            class={`flex w-full items-center justify-between gap-2.5 rounded-lg px-2.5 py-1.5 text-left transition-colors ${
              sub.disabled
                ? 'opacity-40'
                : sub.checked
                  ? 'bg-accent/15 text-ink font-medium'
                  : 'text-ink-2 hover:bg-white/10 hover:text-ink'
            }`}
            onclick={(e) => {
              e.stopPropagation();
              if (sub.disabled) return;
              sub.action?.();
              onClose();
            }}
          >
            <span class="flex min-w-0 items-center gap-2">
              <span class="flex w-4 shrink-0 items-center justify-center">
                {#if sub.checked}
                  <Icon name="check" size={13} class="text-accent" />
                {:else if sub.icon}
                  <Icon name={sub.icon} size={13} class="text-ink-3" />
                {/if}
              </span>
              <span class="truncate">{sub.label}</span>
            </span>
            {#if sub.meta}
              <span class="shrink-0 font-mono-tech text-[10.5px] text-ink-3">{sub.meta}</span>
            {:else if sub.shortcut}
              <kbd class="shrink-0 rounded bg-white/8 px-1.5 py-0.5 text-[10px] text-ink-3">
                {sub.shortcut}
              </kbd>
            {/if}
          </button>
        {/if}
      {/each}
    </div>
  {/if}
</div>
