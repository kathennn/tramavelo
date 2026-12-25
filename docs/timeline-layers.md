# Timeline layers and 2.5D (experimental)

Add small graphics on top of existing shots without rendering each graphic as a full-frame clip. The example cuts from 2D motion graphics to an original 3D set while keeping the device indicator in place. The two choice cards appear later; the project author sets the winner.

[2D source, frame 3](media/timeline-layers/motion.png) · [3D cut, frame 4](media/timeline-layers/cut.png) · [A/B choices, frame 8](media/timeline-layers/choices.png) · [Winner, frame 12](media/timeline-layers/winner.png) · [Review guides at frame 12](media/timeline-layers/guides.png)

## Make the example

From the repository root, with the current `tramavelo` binary on your PATH:

```sh
python3 examples/timeline-layers/make.py /tmp/tramavelo-layers
tramavelo timeline inspect /tmp/tramavelo-layers/project.json --format json
tramavelo timeline preview /tmp/tramavelo-layers/project.json --frame 12 --guides --output /tmp/winner-review.png
tramavelo timeline render /tmp/tramavelo-layers/project.json --threads 2 --output /tmp/layers-frames
```

The script uses the existing 2D motion and 3D sequence commands to build base shots and two thumbnails, without FFmpeg or downloads. The project uses a single 360×640 canvas at 6 fps. The first clip is trimmed to source frames `1..5`. At project frame 4 it cuts to source frame 8 of the 3D set. The same indicator spans the cut. The cards start at frame 6 and choice B wins at frame 12. Preview without `--guides` and PNG render are pixel-identical. `timeline export` uses the same frames before MP4 encoding; FFmpeg remains the default for that export.

## Author a layer

Add optional `layers` to a [timeline project](timeline.md); the schema stays at 1. See the [editable fixture](../examples/timeline-layers/project.json) for working values.

- `at` and `count` define a half-open interval on the project clock. A source trim or cut changes the underlying picture, not layer or key times. Edits that would leave an interval beyond the new project end are rejected; shorten that layer in the JSON first.
- The resolved base clip or transition is always below the layer stack. Increasing `z` places one layer above another; ties follow the order in the JSON. Negative layer `z` still sits above the base shot. A layer can be the background of a graphics group; it does not replace the background inside the existing 3D shot. Existing titles and the caption track are drawn above all these layers.
- `size` is the unscaled layer size in pixels. Optional `clip: [x, y, width, height]` is a fixed rectangle in project pixels, intersected with the canvas. RGBA alpha is multiplied by animated layer opacity, then composited over the layers below. Output is RGB8.
- Every layer starts with a key at local `frame: 0`. A key has a pixel `position` (top-left), optional uniform `scale` (default `1`), `opacity` (default `1`) and outgoing `easing`: `linear`, `hold`, `smooth`, `in` or `out`. The last key holds. Resampling the animated screen-space transform is nearest-neighbor.
- `parallax: {"travel":[42,0],"depth":0.22}` adds an eased offset over the layer interval. Use the same travel and different depths from 0 to 1 for foreground and background graphics. This is screen-space motion with no simulated 3D occlusion.

Layer sources are `png` (local PNG with optional alpha), `solid` (RGBA), `label` (local font), `group` (ordered rectangles and labels with shared keys), or `choices` (two local PNG thumbnails and their labels). Optional `winner: {"from":6,"choice":"b"}` switches that card to a highlighted, labelled winner at layer-local frame 6. The original fixture uses PNG artwork for a moving foreground marker and a group for the device indicator. No remote assets, layered video or automatic voting. Limits include 48 layers total, 12 active at once, 128 keys per layer, and 2,048 pixels per side for a layer's authored size.

## Keep text readable

`safe_area_percent` is the project rectangle, as percent insets `[left, top, right, bottom]`. Layer labels, groups with text and cards must fit inside it while visible, including motion and clipping. The project also checks existing timeline titles and the optional caption track when safe insets are present. Any lettering already baked into a base clip or image is part of the image and cannot be checked as text.

`timeline preview --guides` draws review guides from the project setting (default review insets: 8%, 10%, 8%, 15%). `timeline draft` uses the project setting if one is present, with optional `--safe-area` to override its review guides. The guides never appear in a plain preview, a production PNG sequence or an MP4. They are custom insets, not a promise about any social platform's UI. No publishing or platform upload is included.
