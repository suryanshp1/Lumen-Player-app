# Fullscreen Auto-Hide (Chrome, Cursor & Input Wake) Implementation Plan

> **For agentic workers:** Implement task-by-task following repository conventions and verify with `cargo check`, `cargo test`, `pnpm check`, and `pnpm build`.

**Goal:** Ensure that in fullscreen mode all floating UI chrome (`<header>`, `FloatingOSC`, `Skip` segment pill, `ambient-halo`) and the mouse cursor reliably hide after a short idle period (during both playback and paused states), and wake immediately on physical pointer movement or keyboard/gesture/focus input.

**Architecture:** Pair a pure frontend idle policy helper (`src/lib/idle.ts`) and unified HUD/cursor controller in `App.svelte` with a reference-count-free native macOS cursor helper (`lumen_set_cursor_hidden` calling `[NSCursor setHiddenUntilMouseMoves:]`) in `lumen-macos` plus a CSS `.cursor-hidden` `!important` failsafe in `app.css`. Keyboard/focus input wakes HUD controls without flashing the mouse cursor; physical pointer movement (`>= 3px` delta to ignore synthetic `0px` WebKit `mousemove` events) wakes both HUD and cursor. Exiting fullscreen or losing window focus always restores the cursor immediately.

**Tech Stack:** Objective-C (AppKit `NSCursor`), Rust (`lumen-macos`, Tauri v2), Svelte 5 (runes), TypeScript, Tailwind CSS v4.

## Global Constraints

- Do NOT use `NSCursor.hide` / `unhide` (reference-counted; risk of stuck hidden cursor). Use `[NSCursor setHiddenUntilMouseMoves:]` gated on `win.isKeyWindow && NSApp.isActive`.
- Keep existing `commands.rs` telemetry battery throttling (`set_hud_visible(false)` -> 1 Hz, `true` -> 15 Hz) strictly synchronized with frontend `hudVisible`.
- Do NOT break `LumenVideoView::hitTest:` returning `nil` or existing gesture/context-menu/popover pin guards.
- Always clear `FloatingOSC`'s `hoveringBar` state on fullscreen change and when `!visible` so clicking the Fullscreen button cannot trap `hudPinned = true`.
- Preserve windowed mode behavior: paused controls stay visible when not in fullscreen.

## Policy Matrix

| Element | Fullscreen Idle | On Pointer Move (`>=3px`) / Click / Wheel | On Keyboard / Focus Wake |
|---|---|---|---|
| Top `<header>` | Hidden (`opacity-0`, `pointer-events-none`) | Shown | Shown |
| `FloatingOSC` | Hidden (popovers closed, hover reset) | Shown | Shown |
| `activeSegment` ("Skip ...") | Hidden | Shown | Shown |
| `ambient-halo` | Hidden in fullscreen when idle | Shown only in windowed or active? Hidden when idle in fullscreen (faded out) | Follows HUD |
| Mouse cursor | Hidden (native + CSS `!important`) | Shown | Stays hidden until mouse moves |
| `Buffering...` spinner | Visible while buffering | Visible while buffering | Visible while buffering |
| `InspectorSheet` / `ContextMenu` / `CommandPalette` / `urlModalOpen` | Pin HUD open while active | Pin HUD open | Pin HUD open |
| `GestureOverlay` / `toastMessage` | Transient auto-dismiss (`0.75s` / `2.4s`) | Shown on action | Shown on action |

## Timing Constants

- Windowed playing auto-hide: `1800 ms`
- Fullscreen playing auto-hide: `2500 ms`
- Fullscreen paused auto-hide: `3000 ms`
- Pointer wake hysteresis: `3 px` Euclidean delta (filters WebKit synthetic `0px` events)

## File Changes

- **Modify:** `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m` — Add `lumen_set_cursor_hidden(void *ns_window_ptr, int hidden)` and auto-restore cursor in `onWillExitFS:` and `NSWindowDidResignKeyNotification`.
- **Modify:** `src-tauri/crates/lumen-macos/src/lib.rs` — Export safe `set_cursor_hidden(ns_window_ptr, hidden)` wrapper.
- **Modify:** `src-tauri/src/commands.rs` & `src-tauri/src/lib.rs` — Add and register `set_cursor_hidden(window: Window, hidden: bool)` Tauri command.
- **Modify:** `src/lib/api.ts` — Add typed `setCursorHidden(hidden: boolean)`.
- **Create:** `src/lib/idle.ts` — Pure constants and helpers (`IDLE_HIDE_MS`, `POINTER_WAKE_DELTA_PX`, `getIdleHideDelayMs`, `didPointerMove`).
- **Modify:** `src/app.css` — Add `.cursor-hidden, .cursor-hidden * { cursor: none !important; }`.
- **Modify:** `src/components/FloatingOSC.svelte` — Reset `hoveringBar = false` when `!visible` or `isFullscreen` toggles.
- **Modify:** `src/App.svelte` — Wire `applyHudVisibility`, `wakeHud(source)`, `scheduleHudHide()`, fullscreen enter/exit hooks, `pointermove`/`pointerdown`/`wheel`/`keydown`/`focusin`/`blur`/`visibilitychange`/`gesturestart`/`gesturechange`, hide `ambient-halo` and `activeSegment` when idle in fullscreen, apply `.cursor-hidden` class to root container.

## Tasks

- [x] **Task 1:** Add native macOS `lumen_set_cursor_hidden` shim, focus/exit auto-restore, and Tauri IPC command.
- [x] **Task 2:** Add `src/lib/idle.ts`, `setCursorHidden` API wrapper, and `.cursor-hidden` CSS rule.
- [x] **Task 3:** Fix `FloatingOSC` hover pin leak across fullscreen transitions and `!visible`.
- [x] **Task 4:** Integrate unified `wakeHud` / `hideHud` controller, input listeners, and fullscreen hide policy in `App.svelte`.
- [x] **Task 5:** Verify `cargo check`, `cargo test`, `pnpm check`, `pnpm build`, and pure `idle.ts` unit assertions.
