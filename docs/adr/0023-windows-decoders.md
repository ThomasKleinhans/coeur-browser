# 0023 · H.264 and AAC with the decoders of Windows

Adopted for v0.5.0. Replaces the part of [0010](0010-documents-and-media.md) about H.264 and AAC.

## Problem

Twitch, most live streams and many news and social sites only offer H.264 pictures with AAC sound. The CEF builds that everybody can download leave both out, so these sites showed a player error.

## Choice

1. **Windows decodes.** Windows 11 comes with an AAC decoder, and the graphics card decodes H.264. Coeur hands them the data and ships no decoder of its own for these formats.
2. **Coeur builds its own CEF**, from the same sources as the public builds. Build options announce the formats and keep the H.264, HEVC and AAC code of FFmpeg and OpenH264 out. A short patch opens the AAC decoder of Windows, which Chromium keeps for one rare variant, to all of them, and reads raw AAC files. The options, the patch and the steps are in [`engine`](../../engine/README.md).
3. **Nothing falls back to the processor for H.264.** Decoding on the graphics card costs the least energy and memory. A page is told that H.264 works only when the card can do it, and may then choose another format.
4. **HEVC stays out.** Few sites need it and those that do offer another format.

## Considered

- **FFmpeg's own decoders**, as in Chrome: the simplest build and it works on every PC, but the program would then contain H.264 and AAC decoders, which are covered by patent licences.
- **A decoder downloaded after the installation**: one more thing to update and trust, for formats Windows already reads.
- **Staying without**: no work, but many videos do not play.

## Measured

A 1080p video at 60 pictures per second, on one PC with 20 processor threads, on 29 December 2026. Coeur has this engine, Chrome is the stable version. Neither dropped a picture.

| Format | Memory, Coeur and Chrome | Processor, in % of one core | Video part of the graphics card |
| --- | --- | --- | --- |
| H.264 | 147 and 252 MiB | 18 and 27 | 8.3 % and 8.3 % |
| VP9 | 153 and 255 MiB | 14 and 25 | 4.8 % and 4.7 % |
| AV1 | 149 and 254 MiB | 14 and 27 | 4.2 % and 4.2 % |

Once its tab is hidden or the window minimized, a silent video uses no graphics card and less than 2 % of a core. With no video, Coeur takes as much memory as version 0.4.1.

## Cost

An engine update now needs a build of about four hours on a PC with about 200 GB free, where a download was enough. This can delay a security update by a day.

## Limits

- No H.264 on a PC or virtual machine whose graphics card does not decode it. AAC still works.
- H.264 with 10-bit colours, rare on the web, does not play: graphics cards do not decode it.
- Windows N editions need the Media Feature Pack.
- Pages that decode an AAC file themselves with `decodeAudioData` get an error. Some games and music tools do it. The same file in a player works.
- Calls between browsers use VP8, VP9 or AV1. A call that only offers H.264 has no picture.
- Protected video (Widevine), such as films from paid services, still does not play.
