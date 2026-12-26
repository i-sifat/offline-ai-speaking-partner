//! audio.cpp GGUF adapters over its flat C-API (`audiocpp.h`, ABI 0.7),
//! loaded at runtime with `dlopen(RTLD_LOCAL | RTLD_DEEPBIND)`.
//!
//! Why dlopen/deepbind instead of direct linking: this binary also
//! statically links llama.cpp (via llama-cpp-sys-2), which embeds its
//! own ggml symbols. Directly linking libaudiocpp.so in the same
//! binary made its ggml-Vulkan backend fail to register (symbol
//! interposition; devices seen: CPU only) — measured on the dev host,
//! while the same code in a llama-free binary worked. DEEPBIND makes
//! libaudiocpp resolve its ggml symbols from its own dependency tree
//! first, isolating the two ggml copies.
//!
//! Library location resolution order:
//!   1. `AUDIOCPP_LIB_PATH` (full path to libaudiocpp.so)
//!   2. `AUDIOCPP_LIB_DIR` + "/libaudiocpp.so"
//!   3. `<exe_dir>/libaudiocpp.so`, `<exe_dir>/../lib/libaudiocpp.so`
//!   4. bare "libaudiocpp.so" (loader search / LD_LIBRARY_PATH)
//!
//! One generic session wrapper serves every GGUF family (TTS and ASR):
//! family hint, model path, request options and voice ID come from
//! the caller's profile (`speaking_partner_core::models`).
//!
//! Threading (C-API contract): handles are not thread-safe
//! individually. This struct is `Send` but not `Sync` (Cell marker);
//! the owning conversation thread must serialize calls.

use speaking_partner_core::engines::{AsrEngine, EngineError, EngineResult, TtsEngine};
use std::cell::Cell;
use std::ffi::{c_char, c_void, CString};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Mutex, OnceLock};

// Names mirror the C API on purpose.
#[allow(non_camel_case_types)]
mod ffi {
    use std::ffi::c_char;

    pub enum audiocpp_registry {}
    pub enum audiocpp_model {}
    pub enum audiocpp_session {}
    pub enum audiocpp_options {}
    pub enum audiocpp_request {}
    pub enum audiocpp_result {}

    pub type Status = i32;
    pub const OK: Status = 0;

    #[repr(C)]
    pub struct ModelConfig {
        pub family_hint: *const c_char,
        pub config_id: *const c_char,
        pub weight_id: *const c_char,
        pub model_spec_override: *const c_char,
    }

    #[repr(C)]
    pub struct BackendConfig {
        pub backend: *const c_char,
        pub device: i32,
        pub threads: i32,
    }

    pub type FnRegistryCreate =
        unsafe extern "C" fn(*const c_char, *mut *mut audiocpp_registry) -> Status;
    pub type FnRegistryFree = unsafe extern "C" fn(*mut audiocpp_registry);
    pub type FnModelLoad = unsafe extern "C" fn(
        *mut audiocpp_registry,
        *const c_char,
        *const ModelConfig,
        *const audiocpp_options,
        *mut *mut audiocpp_model,
    ) -> Status;
    pub type FnModelFree = unsafe extern "C" fn(*mut audiocpp_model);
    pub type FnSessionCreate = unsafe extern "C" fn(
        *const audiocpp_model,
        *const c_char,
        *const c_char,
        *const BackendConfig,
        *const audiocpp_options,
        *mut *mut audiocpp_session,
    ) -> Status;
    pub type FnSessionFree = unsafe extern "C" fn(*mut audiocpp_session);
    pub type FnRequestCreate = unsafe extern "C" fn() -> *mut audiocpp_request;
    pub type FnRequestFree = unsafe extern "C" fn(*mut audiocpp_request);
    pub type FnSetText =
        unsafe extern "C" fn(*mut audiocpp_request, *const c_char, *const c_char) -> Status;
    pub type FnSetAudio = unsafe extern "C" fn(
        *mut audiocpp_request,
        *const f32,
        usize,
        i32,
        i32,
    ) -> Status;
    pub type FnSetVoiceId =
        unsafe extern "C" fn(*mut audiocpp_request, *const c_char) -> Status;
    pub type FnSetOption =
        unsafe extern "C" fn(*mut audiocpp_request, *const c_char, *const c_char) -> Status;
    pub type FnSessionRun = unsafe extern "C" fn(
        *mut audiocpp_session,
        *const audiocpp_request,
        *mut *mut audiocpp_result,
    ) -> Status;
    pub type FnResultAudio = unsafe extern "C" fn(
        *const audiocpp_result,
        *mut *const f32,
        *mut usize,
        *mut i32,
        *mut i32,
    ) -> Status;
    pub type FnResultText = unsafe extern "C" fn(
        *const audiocpp_result,
        *mut *const c_char,
        *mut *const c_char,
    ) -> Status;
    pub type FnResultFree = unsafe extern "C" fn(*mut audiocpp_result);
    pub type FnLastError = unsafe extern "C" fn() -> *const c_char;
}

// Platform library loading: dlopen/dlsym on Unix, LoadLibraryA /
// GetProcAddress on Windows (the Windows distributable loads
// audiocpp.dll the same way). RTLD_DEEPBIND on Unix isolates the
// audio.cpp ggml copy from llama.cpp's (see module docs); Windows
// has no equivalent interposition problem for DLLs loaded by path.
#[cfg(unix)]
extern "C" {
    fn dlopen(filename: *const c_char, flag: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
}
#[cfg(windows)]
extern "C" {
    fn LoadLibraryA(filename: *const c_char) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    fn GetLastError() -> u32;
}

fn load_library(cname: &std::ffi::CString) -> *mut c_void {
    #[cfg(unix)]
    unsafe {
        dlopen(cname.as_ptr(), RTLD_LAZY | RTLD_LOCAL | RTLD_DEEPBIND)
    }
    #[cfg(windows)]
    unsafe {
        LoadLibraryA(cname.as_ptr())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = cname;
        ptr::null_mut()
    }
}

fn lookup_symbol(handle: *mut c_void, name: &std::ffi::CString) -> *mut c_void {
    #[cfg(unix)]
    unsafe {
        dlsym(handle, name.as_ptr())
    }
    #[cfg(windows)]
    unsafe {
        GetProcAddress(handle, name.as_ptr())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (handle, name);
        ptr::null_mut()
    }
}

const RTLD_LAZY: i32 = 1;
const RTLD_LOCAL: i32 = 0;
const RTLD_DEEPBIND: i32 = 0x00008;

struct Api {
    registry_create: ffi::FnRegistryCreate,
    registry_free: ffi::FnRegistryFree,
    model_load: ffi::FnModelLoad,
    model_free: ffi::FnModelFree,
    session_create: ffi::FnSessionCreate,
    session_free: ffi::FnSessionFree,
    request_create: ffi::FnRequestCreate,
    request_free: ffi::FnRequestFree,
    request_set_text: ffi::FnSetText,
    request_set_audio: ffi::FnSetAudio,
    request_set_voice_id: ffi::FnSetVoiceId,
    request_set_option: ffi::FnSetOption,
    session_run: ffi::FnSessionRun,
    result_audio: ffi::FnResultAudio,
    result_text: ffi::FnResultText,
    result_free: ffi::FnResultFree,
    last_error: ffi::FnLastError,
    _handle: *mut c_void,
}

// Function pointers + the dlopen handle are safe to share read-only;
// all session state stays in the per-instance handles.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API: OnceLock<Result<Api, String>> = OnceLock::new();

fn dlopen_error() -> String {
    #[cfg(unix)]
    unsafe {
        let ptr = dlerror();
        if ptr.is_null() {
            "unknown loader error".to_string()
        } else {
            std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
    #[cfg(windows)]
    unsafe {
        format!("GetLastError={}", GetLastError())
    }
    #[cfg(not(any(unix, windows)))]
    {
        "unsupported platform".to_string()
    }
}

#[cfg(windows)]
const LIB_FILE: &str = "audiocpp.dll";
#[cfg(not(windows))]
const LIB_FILE: &str = "libaudiocpp.so";

fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("AUDIOCPP_LIB_PATH") {
        out.push(PathBuf::from(p));
    }
    if let Some(d) = std::env::var_os("AUDIOCPP_LIB_DIR") {
        out.push(PathBuf::from(d).join(LIB_FILE));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Shipped layout: <exe>, <exe>/lib/<lib>, <prefix>/lib/<lib>
            out.push(dir.join(LIB_FILE));
            out.push(dir.join("lib").join(LIB_FILE));
            out.push(dir.join("../lib/speaking-partner").join(LIB_FILE));
            out.push(dir.join("../lib").join(LIB_FILE));
        }
    }
    out.push(PathBuf::from(LIB_FILE));
    out
}

fn api() -> EngineResult<&'static Api> {
    API.get_or_init(|| -> Result<Api, String> {
        let mut last_err = String::new();
        for cand in candidate_paths() {
            let cname = CString::new(cand.to_string_lossy().as_bytes())
                .map_err(|_| "invalid library path".to_string())?;
            let handle = load_library(&cname);
            if handle.is_null() {
                last_err = format!("{}: {}", cand.display(), dlopen_error());
                continue;
            }
            unsafe {
                macro_rules! sym {
                    ($name:literal, $ty:ty) => {{
                        let s = CString::new($name).unwrap();
                        let p = lookup_symbol(handle, &s);
                        if p.is_null() {
                            return Err(format!("missing symbol {s:?} in {}", cand.display()));
                        }
                        std::mem::transmute::<*mut c_void, $ty>(p)
                    }};
                }
                return Ok(Api {
                    registry_create: sym!("audiocpp_registry_create", ffi::FnRegistryCreate),
                    registry_free: sym!("audiocpp_registry_free", ffi::FnRegistryFree),
                    model_load: sym!("audiocpp_model_load", ffi::FnModelLoad),
                    model_free: sym!("audiocpp_model_free", ffi::FnModelFree),
                    session_create: sym!("audiocpp_session_create", ffi::FnSessionCreate),
                    session_free: sym!("audiocpp_session_free", ffi::FnSessionFree),
                    request_create: sym!("audiocpp_request_create", ffi::FnRequestCreate),
                    request_free: sym!("audiocpp_request_free", ffi::FnRequestFree),
                    request_set_text: sym!("audiocpp_request_set_text", ffi::FnSetText),
                    request_set_audio: sym!("audiocpp_request_set_audio", ffi::FnSetAudio),
                    request_set_voice_id: sym!(
                        "audiocpp_request_set_voice_id",
                        ffi::FnSetVoiceId
                    ),
                    request_set_option: sym!(
                        "audiocpp_request_set_option",
                        ffi::FnSetOption
                    ),
                    session_run: sym!("audiocpp_session_run", ffi::FnSessionRun),
                    result_audio: sym!("audiocpp_result_audio", ffi::FnResultAudio),
                    result_text: sym!("audiocpp_result_text", ffi::FnResultText),
                    result_free: sym!("audiocpp_result_free", ffi::FnResultFree),
                    last_error: sym!("audiocpp_last_error", ffi::FnLastError),
                    _handle: handle,
                });
            }
        }
        Err(format!(
            "could not load {LIB_FILE} (last: {last_err}); \
             set AUDIOCPP_LIB_PATH or AUDIOCPP_LIB_DIR"
        ))
    })
    .as_ref()
    .map_err(|e| EngineError::new(e.clone()))
}

fn check(api: &Api, context: &str, status: ffi::Status) -> EngineResult<()> {
    if status == ffi::OK {
        Ok(())
    } else {
        let detail = unsafe {
            let ptr = (api.last_error)();
            if ptr.is_null() {
                "unknown".to_string()
            } else {
                std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        };
        Err(EngineError::new(format!(
            "{context} failed (status {status}): {detail}"
        )))
    }
}

fn cstr(s: &str) -> EngineResult<CString> {
    CString::new(s).map_err(|e| EngineError::new(format!("invalid C string: {e}")))
}

struct AudioCppSession {
    api: &'static Api,
    registry: *mut ffi::audiocpp_registry,
    model: *mut ffi::audiocpp_model,
    session: *mut ffi::audiocpp_session,
    _not_sync: std::marker::PhantomData<Cell<()>>,
}

// SAFETY: handles stay on the owning thread by construction.
unsafe impl Send for AudioCppSession {}

impl AudioCppSession {
    fn load(
        model_path: &Path,
        family_hint: Option<&str>,
        task: &str,
        backend: &str,
        device: i32,
        threads: i32,
    ) -> EngineResult<Self> {
        let api = api()?;
        unsafe {
            let mut registry: *mut ffi::audiocpp_registry = ptr::null_mut();
            check(api, "audiocpp_registry_create", (api.registry_create)(ptr::null(), &mut registry))?;

            let path_c = cstr(&model_path.to_string_lossy())?;
            let family_c = match family_hint {
                Some(f) => Some(cstr(f)?),
                None => None,
            };
            let config = ffi::ModelConfig {
                family_hint: family_c.as_ref().map(|c| c.as_ptr()).unwrap_or(ptr::null()),
                config_id: ptr::null(),
                weight_id: ptr::null(),
                model_spec_override: ptr::null(),
            };
            let mut model: *mut ffi::audiocpp_model = ptr::null_mut();
            let status = (api.model_load)(
                registry,
                path_c.as_ptr(),
                &config,
                ptr::null(),
                &mut model,
            );
            if let Err(e) = check(api, "audiocpp_model_load", status) {
                (api.registry_free)(registry);
                return Err(e);
            }

            let task_c = cstr(task)?;
            let mode_c = cstr("offline")?;
            let backend_c = cstr(backend)?;
            let backend_cfg = ffi::BackendConfig {
                backend: backend_c.as_ptr(),
                device,
                threads,
            };
            let mut session: *mut ffi::audiocpp_session = ptr::null_mut();
            let status = (api.session_create)(
                model,
                task_c.as_ptr(),
                mode_c.as_ptr(),
                &backend_cfg,
                ptr::null(),
                &mut session,
            );
            if let Err(e) = check(api, "audiocpp_session_create", status) {
                (api.model_free)(model);
                (api.registry_free)(registry);
                return Err(e);
            }

            Ok(Self {
                api,
                registry,
                model,
                session,
                _not_sync: std::marker::PhantomData,
            })
        }
    }

    fn run(
        &self,
        configure: impl FnOnce(*mut ffi::audiocpp_request) -> EngineResult<()>,
    ) -> EngineResult<*mut ffi::audiocpp_result> {
        unsafe {
            let request = (self.api.request_create)();
            if request.is_null() {
                return Err(EngineError::new("audiocpp_request_create returned null"));
            }
            let outcome = (|| {
                configure(request)?;
                let mut result: *mut ffi::audiocpp_result = ptr::null_mut();
                check(
                    self.api,
                    "audiocpp_session_run",
                    (self.api.session_run)(self.session, request, &mut result),
                )?;
                Ok(result)
            })();
            (self.api.request_free)(request);
            outcome
        }
    }
}

impl Drop for AudioCppSession {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                (self.api.session_free)(self.session);
            }
            if !self.model.is_null() {
                (self.api.model_free)(self.model);
            }
            if !self.registry.is_null() {
                (self.api.registry_free)(self.registry);
            }
        }
    }
}

/// Generic GGUF TTS engine (any audio.cpp TTS family).
pub struct AudioCppTts {
    inner: AudioCppSession,
    request_options: Vec<(String, String)>,
    default_voice: String,
    sample_rate: Mutex<u32>,
}

impl AudioCppTts {
    pub fn load(
        model_path: &Path,
        family_hint: Option<&str>,
        backend: &str,
        device: i32,
        threads: i32,
        request_options: Vec<(String, String)>,
        default_voice: &str,
        expected_sample_rate: u32,
    ) -> EngineResult<Self> {
        let inner = AudioCppSession::load(model_path, family_hint, "tts", backend, device, threads)?;
        Ok(Self {
            inner,
            request_options,
            default_voice: default_voice.to_string(),
            sample_rate: Mutex::new(expected_sample_rate),
        })
    }
}

impl TtsEngine for AudioCppTts {
    fn sample_rate(&self) -> u32 {
        *self.sample_rate.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn synthesize(&mut self, text: &str, voice: &str) -> EngineResult<Vec<f32>> {
        let api = self.inner.api;
        let options = self.request_options.clone();
        let chosen_voice = if voice.is_empty() {
            self.default_voice.clone()
        } else {
            voice.to_string()
        };
        let result = self.inner.run(|request| unsafe {
            let text_c = cstr(text)?;
            check(
                api,
                "audiocpp_request_set_text",
                (api.request_set_text)(request, text_c.as_ptr(), ptr::null()),
            )?;
            if !chosen_voice.is_empty() && chosen_voice != "default" {
                let voice_c = cstr(&chosen_voice)?;
                check(
                    api,
                    "audiocpp_request_set_voice_id",
                    (api.request_set_voice_id)(request, voice_c.as_ptr()),
                )?;
            }
            for (key, value) in &options {
                let k = cstr(key)?;
                let v = cstr(value)?;
                check(
                    api,
                    "audiocpp_request_set_option",
                    (api.request_set_option)(request, k.as_ptr(), v.as_ptr()),
                )?;
            }
            Ok(())
        })?;

        if result.is_null() {
            return Err(EngineError::new("audiocpp returned null result (tts)"));
        }
        let outcome = unsafe {
            let mut samples_ptr: *const f32 = ptr::null();
            let mut frames: usize = 0;
            let mut sr: i32 = 0;
            let mut channels: i32 = 0;
            let status = (api.result_audio)(result, &mut samples_ptr, &mut frames, &mut sr, &mut channels);
            let copied = (|| {
                check(api, "audiocpp_result_audio", status)?;
                if samples_ptr.is_null() || sr <= 0 || channels <= 0 {
                    return Err(EngineError::new("empty audio result"));
                }
                *self.sample_rate.lock().unwrap_or_else(|e| e.into_inner()) = sr as u32;
                let total = frames * channels as usize;
                let all = std::slice::from_raw_parts(samples_ptr, total);
                if channels == 1 {
                    Ok(all.to_vec())
                } else {
                    // Average downmix to mono (see module docs).
                    let ch = channels as usize;
                    Ok(all
                        .chunks_exact(ch)
                        .map(|frame| frame.iter().sum::<f32>() / ch as f32)
                        .collect())
                }
            })();
            (api.result_free)(result);
            copied
        };
        outcome
    }
}

/// Moonshine ASR over audio.cpp GGUF (the ASR path chosen by bench).
pub struct AudioCppMoonshineAsr {
    inner: AudioCppSession,
    sample_rate: u32,
}

impl AudioCppMoonshineAsr {
    pub fn load(model_path: &Path, backend: &str, device: i32, threads: i32) -> EngineResult<Self> {
        let inner = AudioCppSession::load(
            model_path,
            Some("moonshine_asr"),
            "asr",
            backend,
            device,
            threads,
        )?;
        Ok(Self {
            inner,
            sample_rate: 16_000,
        })
    }
}

impl AsrEngine for AudioCppMoonshineAsr {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn transcribe(&mut self, audio: &[f32]) -> EngineResult<String> {
        let api = self.inner.api;
        let result = self.inner.run(|request| unsafe {
            check(
                api,
                "audiocpp_request_set_audio",
                (api.request_set_audio)(
                    request,
                    audio.as_ptr(),
                    audio.len(),
                    self.sample_rate as i32,
                    1,
                ),
            )?;
            Ok(())
        })?;
        if result.is_null() {
            return Err(EngineError::new("audiocpp returned null result (asr)"));
        }
        let outcome = unsafe {
            let mut text_ptr: *const c_char = ptr::null();
            let mut lang_ptr: *const c_char = ptr::null();
            let status = (api.result_text)(result, &mut text_ptr, &mut lang_ptr);
            let copied = (|| {
                check(api, "audiocpp_result_text", status)?;
                if text_ptr.is_null() {
                    return Ok(String::new());
                }
                Ok(std::ffi::CStr::from_ptr(text_ptr).to_string_lossy().into_owned())
            })();
            (api.result_free)(result);
            copied
        };
        outcome
    }
}
