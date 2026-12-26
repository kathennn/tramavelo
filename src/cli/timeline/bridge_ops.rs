use super::*;
use serde_json::Value;
#[cfg(feature = "native-media")]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub(in crate::cli) struct SessionProject(Spec);

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::cli) enum Change {
    Split {
        clip: usize,
        at: usize,
    },
    Move {
        clip: usize,
        to: usize,
    },
    Trim {
        clip: usize,
        start: usize,
        count: usize,
    },
    Audio {
        file: String,
    },
    ClearAudio,
}

impl SessionProject {
    pub(in crate::cli) fn parse(bytes: &[u8]) -> R<Self> {
        Ok(Self(serde_json::from_slice(bytes)?))
    }

    pub(in crate::cli) fn snapshot(&self) -> R<Vec<u8>> {
        Ok(serde_json::to_vec(&self.0)?)
    }

    pub(in crate::cli) fn assets(&self) -> R<BTreeSet<String>> {
        let s = &self.0;
        ensure(
            s.clips.len() <= 256
                && s.sources.len() <= 128
                && s.titles.len() <= 32
                && s.layers.len() <= 128
                && s.fonts.len() <= 16,
            "bridge timeline budget exceeded",
        )?;
        let mut files = BTreeSet::new();
        fn name(p: &Path) -> R<String> {
            Ok(p.to_str()
                .ok_or("bridge asset path must be UTF-8")?
                .to_owned())
        }
        let mut count = 0usize;
        for clip in &s.clips {
            ensure(
                clip.start < 1_000_000
                    && (1..=MAX_FRAMES).contains(&clip.count)
                    && clip.count <= 1_000_000 - clip.start,
                "bridge clip range is out of bounds",
            )?;
            count += clip.count;
            ensure(count <= MAX_FRAMES * 2, "bridge frame budget exceeded")?;
            match s
                .sources
                .get(&clip.source)
                .ok_or("unknown bridge picture source")?
            {
                SourceSpec::Still { path } | SourceSpec::Mp4 { path } => {
                    files.insert(name(path)?);
                }
                SourceSpec::PngSequence { path, .. } => {
                    let prefix = name(path)?;
                    for i in clip.start..clip.start + clip.count {
                        files.insert(format!("{prefix}/frame-{i:06}.png"));
                        ensure(files.len() <= 4_096, "bridge media file budget exceeded")?;
                    }
                }
            }
        }
        if let Some(p) = &s.audio {
            files.insert(name(p)?);
        }
        for title in &s.titles {
            files.insert(name(&title.font)?);
        }
        for layer in &s.layers {
            let mut invalid = false;
            layer.visit_assets(|p| match name(p) {
                Ok(p) => {
                    files.insert(p);
                }
                Err(_) => invalid = true,
            });
            ensure(!invalid, "bridge asset path must be UTF-8")?;
        }
        if let Some(captions) = &s.captions {
            files.extend(s.fonts.values().cloned());
            let track = serde_json::to_value(&captions.track)?;
            if let Some(file) = track.get("file").and_then(Value::as_str) {
                files.insert(file.to_owned());
            }
        }
        Ok(files)
    }

    pub(in crate::cli) fn apply(&self, change: Change) -> R<Self> {
        let mut new = Self::parse(&self.snapshot()?)?;
        let (action, clip, args): (&str, usize, Vec<String>) = match change {
            Change::Audio { file } => {
                new.0.audio = Some(PathBuf::from(file));
                return Ok(new);
            }
            Change::ClearAudio => {
                new.0.audio = None;
                return Ok(new);
            }
            Change::Split { clip, at } => ("split", clip, vec!["--at".into(), at.to_string()]),
            Change::Move { clip, to } => ("move", clip, vec!["--to".into(), to.to_string()]),
            Change::Trim { clip, start, count } => (
                "trim",
                clip,
                vec![
                    "--start".into(),
                    start.to_string(),
                    "--count".into(),
                    count.to_string(),
                ],
            ),
        };
        edit(
            &mut new.0,
            action,
            clip,
            &Opt::parse(&args, &["at", "to", "start", "count"], &[])?,
        )?;
        Ok(new)
    }

    pub(in crate::cli) fn summary(&self, root: &Path) -> R<Value> {
        #[cfg(feature = "native-media")]
        let backend = MediaBackend::Native;
        #[cfg(not(feature = "native-media"))]
        let backend = MediaBackend::Scoped;
        let p = Project::compile(&self.0, root, backend)?;
        Ok(
            json!({"schema": self.0.schema, "width": p.width, "height":p.height,
            "fps":p.fps,"frames":p.total,"has_audio":p.audio.is_some(),"has_captions":p.captions.is_some(),
            "clips":p.clips.iter().enumerate().map(|(index,c)| json!({"index":index,"timeline_start":c.at,
                "source_start":c.spec.start,"count":c.spec.count})).collect::<Vec<_>>() }),
        )
    }

    #[cfg(feature = "native-media")]
    pub(in crate::cli) fn encode(
        &self,
        root: &Path,
        output: &Path,
        stop: &AtomicBool,
        done: &AtomicUsize,
    ) -> R<f64> {
        let project = Project::compile(&self.0, root, MediaBackend::Native)?;
        ensure(
            project.total <= 1_800 && (project.width as u64) * (project.height as u64) <= 2_073_600,
            "bridge export exceeds its frame or canvas budget",
        )?;
        ensure(!stop.load(Ordering::Acquire), "cancelled")?;
        let scratch = Scratch::new(root, "render")?;
        let renderer = project.prepare(&scratch.0, 0, project.total)?;
        let verified = super::super::native_media::write_mp4_with_progress(
            output,
            project.media_settings(),
            project.audio.as_deref(),
            |i| {
                ensure(!stop.load(Ordering::Acquire), "cancelled")?;
                renderer.rgb(i)
            },
            |count| done.store(count, Ordering::Release),
        )?;
        ensure(!stop.load(Ordering::Acquire), "cancelled")?;
        Ok(verified.duration)
    }
}
