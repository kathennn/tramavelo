# Native captions and fonts (experimental)

For short upper subtitle blocks with independent emphasis and margins, see [Short portrait captions](portrait-captions.md).

`tramavelo motion` and `tramavelo timeline` use the same text layout and caption compositor. The captions are drawn into the pixels: motion can draw them during a 2D scene render, and timeline can burn them over PNGs from a 3D render, imported MP4 clips, stills or mixed shots. Neither path uses system fonts or FFmpeg's subtitles filter. `timeline export --media native` also makes the finished MP4 without FFmpeg or ffprobe when its optional media feature is enabled. The separate `video --subtitles` flag still uses FFmpeg; use a composed timeline for native burn-in.

## Prepare and edit cues

Generate editable cues from a known script and a local narration WAV with [experimental narration alignment](narration-alignment.md).

A caption track has one cue source: inline `cues` in the project, or a local `file` ending in `.srt`, `.vtt` or `.json`. JSON cue files contain the same array as `cues`. Plain-text SRT and WebVTT imports render phrases only. They accept `HH:MM:SS,mmm` SRT or `HH:MM:SS.mmm` / `MM:SS.mmm` WebVTT times and preserve phrase line breaks. The WebVTT subset accepts cue identifiers, comments and the `&amp;`, `&lt;`, `&gt;` and `&nbsp;` escapes. It does not interpret cue settings, CSS, regions, voice/HTML tags, or timestamp maps.

To edit text and timing from SRT or WebVTT as JSON, import to a new file, then edit the array or paste it into the project's `cues`:

```sh
tramavelo captions import captions.srt --output cues.json
```

Example array with a two-line phrase and a word cue. The word `y` has no timestamps and is never highlighted. If either endpoint is missing on a token, it stays visible in the base colour and does not receive a highlight. No word timing is inferred from phrase cues.

```json
[
  {"start_ms":100,"end_ms":300,"text":"¿Frío o calor?\nSí, España."},
  {"start_ms":400,"end_ms":800,"words":[
    {"text":"Música","start_ms":400,"end_ms":500},
    {"text":"y"},
    {"text":"acción","start_ms":600,"end_ms":700}
  ]}
]
```

Cue times are absolute milliseconds on the **output** project clock. Frame `i` samples that clock at `i × 1000 / fps`. The start is included; the end is excluded in both phrase and word intervals. Cues must be sorted and non-overlapping. A word cue uses ordered single tokens, with punctuation attached to the intended word; timed words must be inside the cue and may not overlap. The whole phrase stays visible while a cue is active, including gaps between timed words. No cue draws outside its interval. Timeline trims, splits and moves preserve caption times on the output clock, not the underlying shot. Cues beyond the end of a shortened project do not draw; edit the cues explicitly to retime them. The same project clock applies when rendering a frame range.

## Style and burn in

This is the top-level `captions` value in a timeline project on a 480×270 canvas. `x` and `y` locate the first line's baseline. The shared `track` object holds the same properties as a `captions` layer in `motion`:

```json
{
  "x":240,
  "y":193,
  "track":{
    "style":{"size":26,"color":[250,250,250,255],"align":"center","max_width":420},
    "active":[16,24,40,255],
    "highlight":[246,202,91,255],
    "pad":4,
    "file":"cues.json"
  }
}
```

For `motion`, use the `track` properties inside `content` with `"kind":"captions"` and put the baseline coordinates in the layer's `transform`. Motion can also transform or fade that layer with its existing keyframes. Timeline draws a single caption track after composing its clips and titles. In both, `style.size` is in pixels, `color`/`active`/`highlight` are RGBA, and optional `align` is `left`, `center` or `right`. `max_width` wraps at token boundaries when supplied and `line_height` changes baseline spacing. Choose contrast and leave margin on the canvas; long tokens are not split automatically. Inspect captions near the edge or over busy backgrounds.

```sh
tramavelo timeline preview cut.json --frame 15 --output check.png
tramavelo timeline render cut.json --output captioned-frames
tramavelo timeline export cut.json --media native --output captioned.mp4
```

## Fonts and limits

Omitting `style.font`, or using `"font":"default"` without an override, loads the bundled **Noto Sans Display Bold**, already shared with the motion examples. It is distributed under the [SIL Open Font License 1.1](../examples/motion/OFL.txt); `tramavelo captions font-license` prints its notice. Keep the OFL notice with the font when redistributing. The same default can be used for ordinary text layers in `motion`. Existing motion font aliases and timeline titles are unchanged.

For a custom face, put your font in the project directory, add a top-level `"fonts":{"local":"my-font.ttf"}` map in your motion or timeline project, and set `"font":"local"` in the style. Font and cue files resolve inside the project directory. Missing glyphs fail with the font alias and Unicode code point. The tested initial set is left-to-right English and Spanish with ordinary Latin punctuation, including accented vowels, `ñ`, `ü`, `¿` and `¡`. Use precomposed accents (NFC). This is not a complex-script shaper or bidirectional text engine; emoji, complex ligatures and additional scripts are outside this milestone.

Cue files are UTF-8 and limited to 2 MiB, with up to 2,000 cues, up to 12 lines/4,096 bytes per phrase, or up to 128 words of at most 128 bytes per cue. The parser uses the motion time budget (10,000,000 milliseconds) and the shared text compositor's glyph and placement limits. Tests cover SRT and WebVTT import, editable cue arrays, exact interval boundaries, accents and missing glyphs, identical motion/timeline pixels on a shared background, and overlay placement on a trimmed Orbital Relay 3D render. The native media test also decodes the burned-in H.264 frames independently; the caption renderer itself runs with an empty PATH and no fontconfig setup.
