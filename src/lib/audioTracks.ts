import type { TrackInfo } from './types';

// MKV/mpv often emits ISO 639-2/B codes; normalize to ISO 639-1 for reliable Intl.DisplayNames output in WKWebView.
const ISO_639_2B_TO_1: Record<string, string> = {
  alb: 'sq', arm: 'hy', baq: 'eu', bur: 'my', chi: 'zh', zho: 'zh',
  cze: 'cs', ces: 'cs', dut: 'nl', nld: 'nl', eng: 'en', fre: 'fr',
  fra: 'fr', geo: 'ka', kat: 'ka', ger: 'de', deu: 'de', gre: 'el',
  ell: 'el', hin: 'hi', ice: 'is', isl: 'is', ita: 'it', jpn: 'ja',
  kor: 'ko', mac: 'mk', mkd: 'mk', mao: 'mi', mri: 'mi', may: 'ms',
  msa: 'ms', per: 'fa', fas: 'fa', pol: 'pl', por: 'pt', rum: 'ro',
  ron: 'ro', rus: 'ru', slo: 'sk', slk: 'sk', spa: 'es', swe: 'sv',
  tam: 'ta', tel: 'te', tha: 'th', tib: 'bo', bod: 'bo', tur: 'tr',
  ukr: 'uk', vie: 'vi', wel: 'cy', cym: 'cy', ara: 'ar', heb: 'he',
  ben: 'bn', pan: 'pa', mar: 'mr', guj: 'gu', mal: 'ml', kan: 'kn',
  urd: 'ur', fin: 'fi', nor: 'no', dan: 'da', hun: 'hu', ind: 'id',
};

const CODEC_LABELS: Record<string, string> = {
  truehd: 'TrueHD',
  eac3: 'DD+',
  ac3: 'DD',
  dts: 'DCA',
  'dts-hd': 'DCA-HD',
  flac: 'FLAC',
  opus: 'Opus',
  aac: 'AAC',
  mp3: 'MP3',
  pcm_s16le: 'PCM',
  pcm_s24le: 'PCM 24',
  subrip: 'SRT',
  ass: 'ASS',
  ssa: 'SSA',
  webvtt: 'VTT',
  hdmv_pgs_subtitle: 'PGS',
  dvd_subtitle: 'VobSub',
};

let displayNames: Intl.DisplayNames | null = null;
function getDisplayNames(): Intl.DisplayNames | null {
  if (displayNames) return displayNames;
  try {
    displayNames = new Intl.DisplayNames(['en'], { type: 'language', fallback: 'none' });
  } catch {
    displayNames = null;
  }
  return displayNames;
}

export function resolveLanguageName(code?: string | null): string | null {
  if (!code) return null;
  const raw = code.trim().toLowerCase();
  if (!raw || raw === 'und' || raw === 'unk') return null;
  const normalized = ISO_639_2B_TO_1[raw] ?? raw;
  const dn = getDisplayNames();
  if (dn) {
    try {
      const name = dn.of(normalized);
      if (name && name.toLowerCase() !== normalized) return name;
    } catch {
      // ignore invalid BCP-47 subtag
    }
  }
  return raw.toUpperCase();
}

export function formatChannelLayout(channels?: number | null): string {
  if (!channels || channels <= 0) return '';
  if (channels === 1) return 'Mono';
  if (channels === 2) return 'Stereo';
  if (channels === 6) return '5.1';
  if (channels === 8) return '7.1';
  return `${channels}ch`;
}

export function formatCodecLabel(codec?: string | null): string {
  if (!codec) return '';
  const key = codec.trim().toLowerCase();
  return CODEC_LABELS[key] ?? key.toUpperCase();
}

export function formatAudioTrackLabel(track: TrackInfo): {
  primary: string;
  meta: string;
  badges: string[];
} {
  const langName = resolveLanguageName(track.lang);
  const title = track.title?.trim() || '';
  const primary =
    langName && title && !title.toLowerCase().includes(langName.toLowerCase())
      ? `${langName} — ${title}`
      : langName || title || `Track ${track.id}`;

  const metaParts = [
    formatChannelLayout(track['demux-channel-count']),
    formatCodecLabel(track.codec),
  ].filter(Boolean);

  const badges: string[] = [];
  if (track.default) badges.push('Default');
  if (track.forced) badges.push('Forced');
  if (track['hearing-impaired']) badges.push('HI');
  if (track.external) badges.push('Ext');

  return { primary, meta: metaParts.join(' · '), badges };
}

export function formatSubTrackLabel(track: TrackInfo): {
  primary: string;
  meta: string;
  badges: string[];
} {
  const langName = resolveLanguageName(track.lang);
  const title = track.title?.trim() || '';
  const primary =
    langName && title && !title.toLowerCase().includes(langName.toLowerCase())
      ? `${langName} — ${title}`
      : langName || title || `Subtitle ${track.id}`;

  const meta = formatCodecLabel(track.codec);
  const badges: string[] = [];
  if (track.default) badges.push('Default');
  if (track.forced) badges.push('Forced');
  if (track['hearing-impaired']) badges.push('SDH');
  if (track.external) badges.push('Ext');

  return { primary, meta, badges };
}
