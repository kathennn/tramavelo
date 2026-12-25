# Short portrait captions (experimental)

Choose an upper caption band with editable margins, separate regular and active fonts, and optional contrast backing. The original example checks accented Spanish letters and inverted punctuation, with the caption group held in place as emphasis moves between words and the source cuts from 2D to 3D.

[Active word in the 2D shot](media/portrait-captions/motion-active.png) · [Active word after the 3D cut](media/portrait-captions/wide-active.png) · [Gap without a highlight](media/portrait-captions/wide-untimed.png) · [Untimed phrase on two lines](media/portrait-captions/wide-phrase.png) · [The same 3D frame at 720×1280](media/portrait-captions/wide-720.png)

## Prepare short groups

The [example cues](../examples/portrait-captions/cues.json) use a whole-phrase interval and optional per-word timing. You can write/edit those markers, import a plain phrase file, or use the [known-script timing workflow](captions.md) as a starting point. Review estimated timing before using it.

```sh
tramavelo captions group timed-words.json --max-words 6 --output short-cues.json
```

The command aims for short groups of 3 to 6 words. It never crosses a source phrase boundary. A split uses an existing timed word start, and keeps original word start/end values and punctuation. It can leave a short group when the original phrasing or timing requires it. If a long cue doesn't have enough timed boundaries, edit it by hand; the command will not guess timing. Short plain-text cues, including their authored line breaks, are kept unchanged. Phrase visibility and timed emphasis use half-open intervals: exactly at the end timestamp, that cue or highlight has ended. Untimed or partially timed words never highlight.

## Place and style a track

Use the [editable preset](../examples/portrait-captions/track.json) in either renderer. In `motion`, add caption content to a top-level layer without a transform. In `timeline`, set the caption track `x` and `y` to `0`; the portrait style handles placement. Legacy caption settings remain available when `portrait` is omitted.

- `portrait.top_percent` is the top edge of the caption box. `margins_percent` gives the left and right insets, and `reserved_percent` lists `[left, top, width, height]` rectangles for other overlays. These values are percentages of the actual portrait canvas. Use the timeline safe area as an additional check when set.
- The normal `style` chooses the inactive font, size, color and alignment. `portrait.active_style` separately chooses the active font, size and color. Font aliases refer to project-local files; the example uses regular and bold Noto Sans Mono. Both sizes and caption padding scale from a 360-pixel-wide reference.
- `portrait.backing` optionally colors the whole phrase box and `portrait.active_backing` the active word. Use contrasting colors on the background in which the captions will appear. The renderer reserves space for both weights when it measures a timed word, so switching weight never moves another word or wraps the line differently.
- At most two lines are allowed. A too-long group, a word that does not fit, or a block that intersects a reserved rectangle is reported with cue number and time. Shorten the group, adjust margins, move the caption band or reduce the font size. The renderer does not silently shrink or clip it.

## Try the example

```sh
python3 examples/portrait-captions/make.py /tmp/captions-360
python3 examples/portrait-captions/make.py /tmp/captions-720 --width 720
tramavelo timeline preview /tmp/captions-360/project.json --frame 3 --output /tmp/caption-360.png
tramavelo timeline preview /tmp/captions-720/project.json --frame 3 --output /tmp/caption-720.png
```

The demo uses a reserved device band at the bottom, with no overlap from the upper captions. Tests compare the actual caption pixels in motion and timeline, the states before and after exact timing boundaries, and unchanged neighboring words across weight changes at both resolutions. No automatic translation, published video or platform-specific subtitle collision guarantee is included.
