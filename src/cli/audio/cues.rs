//! Project-local one-shot sounds on the sample or edit-event clock.
use super::{ensure, local_input, source::Wav, Role, Track, R, RATE};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_LIBRARY_BYTES: u64 = 64 * 1024;
const MAX_CUE_FRAMES: u64 = RATE as u64 * 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CueSpec {
    library: PathBuf,
    #[serde(default)]
    events: Vec<Event>,
    placements: Vec<Placement>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    schema: u32,
    sounds: Vec<Sound>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sound {
    id: String,
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    id: String,
    #[serde(default)]
    at: Option<u64>,
    #[serde(default)]
    frame: Option<u64>,
    #[serde(default)]
    fps: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    cue: String,
    #[serde(default)]
    at: Option<u64>,
    #[serde(default)]
    event: Option<String>,
    #[serde(default)]
    offset_samples: i64,
    #[serde(default = "default_gain")]
    gain_db: f64,
}

fn default_gain() -> f64 {
    -18.
}

#[derive(Serialize)]
pub(super) struct Mark {
    pub(super) cue: String,
    pub(super) event: Option<String>,
    pub(super) start_sample: u64,
    pub(super) end_sample: u64,
}

fn id(value: &str) -> bool {
    (1..=40).contains(&value.len())
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

pub(super) fn compile(spec: CueSpec, root: &Path, length: u64) -> R<(Vec<Track>, Vec<Mark>)> {
    ensure(
        (1..=64).contains(&spec.placements.len()),
        "sound cues require 1..=64 placements",
    )?;
    ensure(
        spec.events.len() <= 64,
        "sound cues accept at most 64 edit events",
    )?;
    let p = local_input(root, &spec.library, "json")?;
    let meta = p.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= MAX_LIBRARY_BYTES,
        "sound cue library must be a regular JSON file at most 64 KiB",
    )?;
    let mut data = Vec::new();
    File::open(p)?
        .take(MAX_LIBRARY_BYTES + 1)
        .read_to_end(&mut data)?;
    ensure(
        data.len() as u64 <= MAX_LIBRARY_BYTES,
        "sound cue library exceeds 64 KiB",
    )?;
    let library: Library = serde_json::from_slice(&data)?;
    ensure(library.schema == 1, "sound cue library schema must be 1")?;
    ensure(
        (1..=32).contains(&library.sounds.len()),
        "sound cue library requires 1..=32 sounds",
    )?;
    let mut sounds = BTreeMap::new();
    for s in library.sounds {
        ensure(
            id(&s.id),
            "sound cue id must have 1..=40 ASCII letters, digits, underscores or hyphens",
        )?;
        let p =
            local_input(root, &s.path, "wav").map_err(|e| format!("sound cue {}: {e}", s.id))?;
        let frames = Wav::open(&p, 0, None)
            .map_err(|e| format!("sound cue {}: {e}", s.id))?
            .frames();
        ensure(
            (1..=MAX_CUE_FRAMES).contains(&frames),
            &format!("sound cue {} must be at most two seconds", s.id),
        )?;
        ensure(
            sounds.insert(s.id.clone(), (s.path, frames)).is_none(),
            &format!("duplicate sound cue {}", s.id),
        )?;
    }
    let mut events = BTreeMap::new();
    for e in spec.events {
        ensure(
            id(&e.id),
            "edit event id must have 1..=40 ASCII letters, digits, underscores or hyphens",
        )?;
        let at = match (e.at, e.frame, e.fps) {
            (Some(at), None, None) => at,
            (None, Some(frame), Some(fps)) if (1..=240).contains(&fps) => {
                frame
                    .checked_mul(u64::from(RATE))
                    .ok_or("edit event frame time overflows")?
                    / u64::from(fps)
            }
            _ => {
                return Err(format!(
                    "edit event {} needs at, or both frame and integer fps (1..=240)",
                    e.id
                )
                .into())
            }
        };
        ensure(
            at < length,
            &format!("edit event {} is outside the mix", e.id),
        )?;
        ensure(
            events.insert(e.id.clone(), at).is_none(),
            &format!("duplicate edit event {}", e.id),
        )?;
    }
    let mut tracks = Vec::with_capacity(spec.placements.len());
    let mut marks = Vec::with_capacity(spec.placements.len());
    for (i, p) in spec.placements.into_iter().enumerate() {
        let (path, frames) = sounds
            .get(&p.cue)
            .ok_or_else(|| format!("sound placement {i}: unknown sound cue {}", p.cue))?;
        ensure(
            (-60. ..=0.).contains(&p.gain_db),
            &format!("sound placement {i}: gain_db must be -60..=0"),
        )?;
        ensure(
            p.offset_samples.unsigned_abs() <= u64::from(RATE) * 5,
            &format!("sound placement {i}: offset cannot exceed five seconds"),
        )?;
        let at = match (p.at, &p.event) {
            (Some(at), None) if p.offset_samples == 0 => at,
            (None, Some(e)) => events.get(e).copied().ok_or_else(|| format!("sound placement {i}: unknown edit event {e}"))?.checked_add_signed(p.offset_samples).ok_or_else(|| format!("sound placement {i}: edit event offset puts the sound before the project or overflows"))?,
            _ => return Err(format!("sound placement {i} needs at without offset, or event with an optional offset_samples").into()),
        };
        let end = at
            .checked_add(*frames)
            .filter(|&end| end <= length)
            .ok_or_else(|| format!("sound placement {i} extends past the mix length"))?;
        tracks.push(Track {
            path: path.clone(),
            role: Role::Effects,
            at,
            source_start: 0,
            source_count: None,
            gain_db: p.gain_db,
            fade_in_samples: 0,
            fade_out_samples: 0,
        });
        marks.push(Mark {
            cue: p.cue,
            event: p.event,
            start_sample: at,
            end_sample: end,
        });
    }
    Ok((tracks, marks))
}
