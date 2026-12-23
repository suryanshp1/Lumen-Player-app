<script lang="ts" module>
  import Play from '@lucide/svelte/icons/play';
  import Pause from '@lucide/svelte/icons/pause';
  import SkipBack from '@lucide/svelte/icons/skip-back';
  import SkipForward from '@lucide/svelte/icons/skip-forward';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import RotateCw from '@lucide/svelte/icons/rotate-cw';
  import StepBack from '@lucide/svelte/icons/step-back';
  import StepForward from '@lucide/svelte/icons/step-forward';
  import Volume2 from '@lucide/svelte/icons/volume-2';
  import VolumeX from '@lucide/svelte/icons/volume-x';
  import Captions from '@lucide/svelte/icons/captions';
  import AudioLines from '@lucide/svelte/icons/audio-lines';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Cast from '@lucide/svelte/icons/cast';
  import Maximize from '@lucide/svelte/icons/maximize';
  import Minimize2 from '@lucide/svelte/icons/minimize-2';
  import PictureInPicture2 from '@lucide/svelte/icons/picture-in-picture-2';
  import LayoutGrid from '@lucide/svelte/icons/layout-grid';
  import Folder from '@lucide/svelte/icons/folder';
  import FolderPlus from '@lucide/svelte/icons/folder-plus';
  import Server from '@lucide/svelte/icons/server';
  import Cpu from '@lucide/svelte/icons/cpu';
  import Search from '@lucide/svelte/icons/search';
  import Settings2 from '@lucide/svelte/icons/settings-2';
  import EyeOff from '@lucide/svelte/icons/eye-off';
  import Clapperboard from '@lucide/svelte/icons/clapperboard';
  import Tv from '@lucide/svelte/icons/tv';
  import History from '@lucide/svelte/icons/history';
  import Command from '@lucide/svelte/icons/command';
  import Video from '@lucide/svelte/icons/video';
  import X from '@lucide/svelte/icons/x';
  import Plus from '@lucide/svelte/icons/plus';
  import Link from '@lucide/svelte/icons/link';
  import Activity from '@lucide/svelte/icons/activity';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import ScanText from '@lucide/svelte/icons/scan-text';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Check from '@lucide/svelte/icons/check';
  import Brush from '@lucide/svelte/icons/brush';
  import Camera from '@lucide/svelte/icons/camera';
  import Info from '@lucide/svelte/icons/info';
  import Library from '@lucide/svelte/icons/library';
  import Keyboard from '@lucide/svelte/icons/keyboard';
  import Gauge from '@lucide/svelte/icons/gauge';
  import Languages from '@lucide/svelte/icons/languages';
  import Ratio from '@lucide/svelte/icons/ratio';
  import Crop from '@lucide/svelte/icons/crop';
  import ZoomIn from '@lucide/svelte/icons/zoom-in';
  import FastForward from '@lucide/svelte/icons/fast-forward';
  import Sun from '@lucide/svelte/icons/sun';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Repeat from '@lucide/svelte/icons/repeat';
  import Hand from '@lucide/svelte/icons/hand';

  /** One line set (Lucide), one stroke, one colour (currentColor). */
  const ICONS = {
    play: Play,
    pause: Pause,
    prev: SkipBack,
    next: SkipForward,
    rewind: RotateCcw,
    forward: RotateCw,
    'step-back': StepBack,
    'step-fwd': StepForward,
    volume: Volume2,
    mute: VolumeX,
    subtitles: Captions,
    audio: AudioLines,
    sliders: SlidersHorizontal,
    cast: Cast,
    fullscreen: Maximize,
    'exit-fullscreen': Minimize2,
    pip: PictureInPicture2,
    library: LayoutGrid,
    shelf: Library,
    folder: Folder,
    'folder-plus': FolderPlus,
    server: Server,
    ai: Cpu,
    anime: Brush,
    search: Search,
    settings: Settings2,
    incognito: EyeOff,
    shield: EyeOff,
    film: Clapperboard,
    tv: Tv,
    clock: History,
    command: Command,
    camera: Video,
    photo: Camera,
    x: X,
    plus: Plus,
    link: Link,
    activity: Activity,
    signal: Gauge,
    trash: Trash2,
    refresh: RefreshCw,
    text: ScanText,
    chevron: ChevronRight,
    check: Check,
    info: Info,
    keyboard: Keyboard,
    languages: Languages,
    ratio: Ratio,
    crop: Crop,
    'zoom-in': ZoomIn,
    'fast-forward': FastForward,
    sun: Sun,
    'folder-open': FolderOpen,
    repeat: Repeat,
    hand: Hand,
  } as const;

  export type IconName = keyof typeof ICONS;
</script>

<script lang="ts">
  interface Props {
    name: IconName | string;
    size?: number;
    class?: string;
    stroke?: number;
  }
  let { name, size = 18, class: className = '', stroke = 1.75 }: Props = $props();

  const Cmp = $derived(ICONS[name as IconName] ?? Info);
  // Solid transport glyphs read better filled at small sizes.
  const filled = $derived(name === 'play' || name === 'pause');
</script>

<Cmp
  {size}
  strokeWidth={stroke}
  class={className}
  fill={filled ? 'currentColor' : 'none'}
  aria-hidden="true"
/>
