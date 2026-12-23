# CoreAudio Exclusive-Mode HDMI Bitstream Physical Format Patch Reference

This directory tracks the optional `mpv` `ao_coreaudio_exclusive.c` patch for lossless
compressed bitstream passthrough over HDMI 2.1 eARC on Apple Silicon.

## Physical Format Negotiation Order

| Stream Type | Primary FourCC | Hex | Fallback Chain | Geometry |
| --- | --- | --- | --- | --- |
| AC-3 / DTS | `'cac3'` | `0x63616333` | LPCM | 48,000 Hz, 2 ch, 16-bit IEC 61937 |
| E-AC-3 + JOC | `'cc+3'` | `0x63632b33` | `'cd+3'` -> `'cec3'` -> LPCM | 192,000 Hz, 2 ch, 16-bit IEC 61937 |
| TrueHD MAT 2.0 | `'mtc+'` | `0x6d74632b` | `'mtct'` -> LPCM | 768,000 Hz, 2 ch, 16-bit (61,440 B/pkt) |
| DSD (DoP) | `--audio-spdif=dsd` | N/A | PCM | Native mpv 0.42.0 DoP |

## Runtime Safety Contract

Lumen Player's `lumen-macos` crate queries `kAudioStreamPropertyAvailablePhysicalFormats`
dynamically on the active CoreAudio output stream and never assumes an undocumented
FourCC is advertised by a given HDMI sink or future macOS release. When a FourCC is
absent, Lumen Player automatically falls back down the cascade to multichannel LPCM.
