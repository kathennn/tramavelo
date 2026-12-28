# Project templates (experimental)

A template creates ordinary editable Tramavelo JSON and copies declared local assets into a new project directory. It does not change the source template, render a video, install anything, download assets, or execute scripts. The CLI and project JSON work without an account. The four built-in templates use the same schema as imported files; examples ship as source plus assets. These commands are available in current source builds.

## Browse and create

```sh
tramavelo templates list
tramavelo templates list --format json
tramavelo templates create curiosity --output curiosity-project
tramavelo motion curiosity-project/project.json --frame 83 --output curiosity-83.png
```

| Template ID | First output | Contents |
| --- | --- | --- |
| `curiosity` | `project.json` (motion) | A vertical hook, two explanation panels, timed phrase captions, recap and progress bar. |
| `story-beats` | `project.json` (motion) | A 4-second vertical story card: particle burst, glowing accent bar, animated counter, outlined kicker and title with an overshoot entrance, and a slow camera push. Fields: kicker, title, number, accent. |
| `interactive-series` | `project.json` and `cover.json` (motion) | An original vertical series with a radio motif, editable beats, previous winner, ending choices and a matching cover. |
| `showcase-3d` | `scene.json` (procedural scene) | Solid 3D primitives, a pedestal, lighting and a turntable clip. Use `scene build`, then render the GLB with `--camera camera --clip Turn`. |
| `title-transition` | `project.json` (timeline) | Two original PNG title plates and an editable dissolve in frames. Inspect or preview with `timeline`; no media tool is needed to preview these plates. |

Catalog JSON includes each template ID, display name, description, origin, file/format list and editable fields with defaults and limits. `--values VALUES.json` applies typed overrides when creating or checking a template. Values not given use defaults; unknown fields and invalid values fail. After creation, edit and render the native [motion](motion-2d.md), [scene](procedural-3d.md) or [timeline](timeline.md) file normally. Creating another project never overwrites a previous one.

## Interactive series example

The four stills below are native renders of editable template projects: the cover, the first episode's choices, the continuation's result banner, and the finale without voting.

| Cover | A/B choices | Previous winner | Finale |
| --- | --- | --- | --- |
| [<img src="media/templates/series-cover.png" width="160" alt="Señal perdida cover with a stylized radio and its title">](media/templates/series-cover.png) | [<img src="media/templates/series-choices.png" width="160" alt="End of the first part, with two choice cards and icons">](media/templates/series-choices.png) | [<img src="media/templates/series-winner.png" width="160" alt="Opening of part two, marking choice A as the previous winner">](media/templates/series-winner.png) | [<img src="media/templates/series-finale.png" width="160" alt="Finale with a closing line and no vote">](media/templates/series-finale.png) |

The short `Señal perdida` starter is a technical demonstration, not a produced episode or a recreation of someone else's material. It uses the current 2D motion layers. Fill in your own story, or edit the resulting motion projects to extend or retime them. A shared title, part, accent, background and type size feed the episode and its cover. Adjust `header_y` and `cards_y` for the desired clearance and inspect longer text in a still at the relevant time. These are editable screen positions, not a fixed platform safe-area guarantee.

```sh
tramavelo templates create interactive-series --output series-intro
printf '%s\n' '{"episode":"continuation","part":2,"winner":"a","previous_a":"Leer el registro"}' > continuation.json
tramavelo templates create interactive-series --values continuation.json --output series-02
printf '%s\n' '{"episode":"finale","part":3,"winner":"b","previous_b":"Seguir la señal"}' > finale.json
tramavelo templates create interactive-series --values finale.json --output series-03
tramavelo motion series-02/cover.json --frame 0 --output cover-02.png
tramavelo motion series-02/project.json --frame 12 --output previous-winner.png
tramavelo motion series-02/project.json --frame 238 --output choices.png
```

`episode` is `premiere`, `continuation` or `finale`. Set `winner` to `a`, `b` or `none`; `previous_a` and `previous_b` are the previous part's choice labels, separate from `choice_a` and `choice_b` for the current part. The premiere has no result banner. A continuation can show the manually set result in its opening, then display two new choices with local thumbnail assets. The finale has an ending instead of a new vote. The 12-second timing is just for inspecting each state quickly. At 24 fps, sample frame 12 for the result and frame 238 for end cards. The schema has no access to comments, platform accounts or publishing. Advanced cross-shot overlays and caption styles are separate roadmap work; this starter uses existing layers and ordinary editable JSON.

## Import your own

```sh
tramavelo templates check examples/templates/custom-signal-card.json --format json
tramavelo templates import examples/templates/custom-signal-card.json --catalog local-catalog
tramavelo templates list --catalog local-catalog --format json
printf '%s\n' '{"title":"RADIO DE NOCHE"}' > card-values.json
tramavelo templates create custom-signal-card --catalog local-catalog --values card-values.json --output my-card
tramavelo motion my-card/project.json --frame 0 --output my-card.png
```

The catalog is an explicit local directory. Import stores a copy of the original template and its declared assets under its ID. It does not register an external path or take a dependency on the source directory. Built-in IDs and existing imports cannot be replaced. Check validates the template, its assets and the output for the selected values without leaving project files. Import checks the defaults. Create validates the output for the requested values before publishing the new directory. All branches are checked for well-formed markers, and each selected branch is checked by its native project loader. Check each non-default state you intend to ship by passing its values file.

### Format, schema 1

Start from [`custom-signal-card.json`](../examples/templates/custom-signal-card.json). A template object has `schema: 1`, a lowercase ASCII `id`, `title`, `description`, and `projects`. `fields` and `assets` are optional maps. IDs start with a lowercase letter and allow letters, digits, hyphens and underscores, up to 48 characters. `projects` maps simple `.json` basenames to an object with `kind` (`motion`, `scene` or `timeline`) and `content` (the normal native project JSON with optional markers).

- Field types use `kind` and a `default`: `text` with `max_chars` (1–240, no control characters), `integer` with `min`/`max`, `rgba` with four bytes, `choice` with unique option IDs, or `boolean`.
- Asset keys point to files below `assets/`, relative to the source template. Use PNG/JPEG images, TTF/OTF fonts or JSON data. Each declared file must exist, and its resolved path must stay inside the source template directory. Absolute paths, parent segments, URLs and symlinks escaping the directory are rejected. Bundled thumbnail and plate PNGs are original Tramavelo example art, covered by the repository license; the default motion font remains OFL as documented with the [font notice](captions.md#fonts-and-limits).
- `{ "$field": "title" }` substitutes a typed field value; `{ "$asset": "logo" }` substitutes its copied local path. `{ "$text": ["Part ", { "$field": "part" }] }` joins text and integer parts. `{ "$select": "episode", "cases": {"premiere": {}, "continuation": {}, "finale": {}} }` chooses a JSON subtree. Provide one case for each choice value or for both boolean values (`"true"`, `"false"`). There are no functions, shell strings, environment expansion, dynamic keys or remote imports. Markers are only interpreted in the template itself; field values are data.
- Motion and procedural scene outputs use their existing validators. Timeline templates support local stills and PNG sequences, with captions and titles; audio and MP4 can be added to the resulting project, but are not read by template validation. This keeps creation in process and independent of media executables. Use stock runtime resources such as the bundled default motion font where possible, or list fonts as local assets.

Limits: 512 KiB template JSON, 64 KiB values JSON, up to 40 fields, 32 asset aliases, 4 project files, 1 MiB per expanded project, 4 MiB per asset and 16 MiB of asset bytes total. An imported catalog can list up to 128 entries. The native project format's own validations still apply, for example its canvas limits, duration, font coverage, and procedural geometry budget.
