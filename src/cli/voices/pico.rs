//! Safe, bounded wrapper around the pinned Pico API. One engine per invocation.
use crate::cli::R;
use std::{
    ffi::{c_char, c_void, CString},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr,
};

type Handle = *mut c_void;
const OK: i32 = 0;
const IDLE: i32 = 200;
const BUSY: i32 = 201;
const PCM16: i16 = 1;
const MSG: usize = 200;
const ARENA: usize = 4 * 1024 * 1024;
const VOICE: &[u8] = b"TramaveloVoice\0";

extern "C" {
    fn pico_initialize(memory: *mut c_void, size: u32, system: *mut Handle) -> i32;
    fn pico_terminate(system: *mut Handle) -> i32;
    fn pico_loadResource(system: Handle, filename: *const u8, res: *mut Handle) -> i32;
    fn pico_getResourceName(system: Handle, res: Handle, name: *mut c_char) -> i32;
    fn pico_createVoiceDefinition(system: Handle, name: *const u8) -> i32;
    fn pico_addResourceToVoiceDefinition(
        system: Handle,
        name: *const u8,
        resource: *const u8,
    ) -> i32;
    fn pico_newEngine(system: Handle, name: *const u8, engine: *mut Handle) -> i32;
    fn pico_disposeEngine(system: Handle, engine: *mut Handle) -> i32;
    fn pico_resetEngine(engine: Handle, mode: i32) -> i32;
    fn pico_putTextUtf8(engine: Handle, text: *const u8, len: i16, sent: *mut i16) -> i32;
    fn pico_getData(
        engine: Handle,
        out: *mut c_void,
        capacity: i16,
        received: *mut i16,
        kind: *mut i16,
    ) -> i32;
}

#[repr(align(16))]
#[allow(dead_code)]
struct Cell([u8; 16]);

pub(super) struct Pico {
    // Handles point into this allocation. Rust owns it until Pico is disposed.
    arena: Box<[Cell]>,
    engine: Handle,
    system: Handle,
    initialized: bool,
}

impl Pico {
    pub(super) fn open(ta: &Path, sg: &Path) -> R<Self> {
        let mut pico = Self {
            arena: (0..ARENA / 16).map(|_| Cell([0; 16])).collect(),
            engine: ptr::null_mut(),
            system: ptr::null_mut(),
            initialized: false,
        };
        let ta = CString::new(ta.as_os_str().as_bytes())?;
        let sg = CString::new(sg.as_os_str().as_bytes())?;
        // SAFETY: storage is aligned, uniquely held and fixed for Pico's lifetime.
        // Paths and names are NUL terminated. Resource bytes are selected by the catalog;
        // optional packs are checked and copied into the private scratch before this call.
        unsafe {
            check(
                "initialization",
                pico_initialize(
                    pico.arena.as_mut_ptr().cast(),
                    ARENA as u32,
                    &mut pico.system,
                ),
            )?;
            pico.initialized = true;
            let voice = VOICE.as_ptr();
            check(
                "voice definition",
                pico_createVoiceDefinition(pico.system, voice),
            )?;
            for file in [&ta, &sg] {
                let mut resource = ptr::null_mut();
                check(
                    "voice resource load",
                    pico_loadResource(pico.system, file.as_ptr().cast(), &mut resource),
                )?;
                let mut name = [0u8; MSG];
                check(
                    "voice resource name",
                    pico_getResourceName(pico.system, resource, name.as_mut_ptr().cast()),
                )?;
                if !name.contains(&0) {
                    return Err("Pico returned an unterminated resource name".into());
                }
                check(
                    "adding the voice resource",
                    pico_addResourceToVoiceDefinition(pico.system, voice, name.as_ptr()),
                )?;
            }
            check(
                "opening the voice",
                pico_newEngine(pico.system, voice, &mut pico.engine),
            )?;
        }
        Ok(pico)
    }

    pub(super) fn speak(
        &mut self,
        plain: &str,
        pace: u16,
        intensity: u16,
        mut write: impl FnMut(&[i16]) -> R<()>,
    ) -> R<()> {
        // `volume` is Pico's engine-level loudness control. Raw script cannot contain markup.
        let text = CString::new(if intensity == 100 {
            format!("<speed level='{pace}'>{plain}</speed>")
        } else {
            format!("<speed level='{pace}'><volume level='{intensity}'>{plain}</volume></speed>")
        })?;
        let bytes = text.as_bytes_with_nul();
        let _: i16 = bytes.len().try_into()?;
        // SAFETY: the engine belongs to self. Input and aligned PCM output buffers live
        // across calls, have the exact declared capacities, and are not retained by Pico.
        unsafe {
            check("reset", pico_resetEngine(self.engine, 0))?;
        }
        let mut offset = 0;
        let mut no_progress = 0usize;
        while offset < bytes.len() {
            let mut sent = 0i16;
            unsafe {
                check(
                    "text input",
                    pico_putTextUtf8(
                        self.engine,
                        bytes[offset..].as_ptr(),
                        (bytes.len() - offset) as i16,
                        &mut sent,
                    ),
                )?;
            }
            if sent < 0 || sent as usize > bytes.len() - offset {
                return Err("Pico returned an invalid input count".into());
            }
            offset += sent as usize;
            let mut produced = false;
            loop {
                let mut pcm = [0i16; 512];
                let mut got = 0;
                let mut kind = 0;
                let state = unsafe {
                    pico_getData(
                        self.engine,
                        pcm.as_mut_ptr().cast(),
                        1024,
                        &mut got,
                        &mut kind,
                    )
                };
                if !matches!(state, IDLE | BUSY) {
                    return Err(format!("Pico failed during synthesis (status {state})").into());
                }
                if !(0..=1024).contains(&got) || got % 2 != 0 || (got != 0 && kind != PCM16) {
                    return Err("Pico returned invalid PCM output".into());
                }
                if got != 0 {
                    write(&pcm[..got as usize / 2])?;
                    produced = true;
                    no_progress = 0;
                } else {
                    no_progress += 1;
                    if no_progress > 8192 {
                        return Err("Pico did not advance synthesis".into());
                    }
                }
                if state == IDLE {
                    break;
                }
            }
            if sent == 0 && !produced {
                return Err("Pico did not consume input".into());
            }
        }
        Ok(())
    }
}

fn check(op: &str, result: i32) -> R<()> {
    if result == OK {
        Ok(())
    } else {
        Err(format!("Pico {op} failed (status {result})").into())
    }
}

impl Drop for Pico {
    fn drop(&mut self) {
        // SAFETY: open initialized the system on success and engine is null until created.
        unsafe {
            if !self.engine.is_null() {
                pico_disposeEngine(self.system, &mut self.engine);
            }
            if self.initialized {
                pico_terminate(&mut self.system);
            }
        }
    }
}
