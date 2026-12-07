//! Minimal libmpv client bindings, loaded at runtime.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::PathBuf;

use libloading::Library;

const EVENT_SHUTDOWN: c_int = 1;
const EVENT_END_FILE: c_int = 7;
const END_FILE_REASON_ERROR: c_int = 4;

#[repr(C)]
struct RawEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct RawEndFile {
    reason: c_int,
    error: c_int,
}

type Handle = *mut c_void;

#[derive(Clone, Copy)]
struct Api {
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    destroy: unsafe extern "C" fn(Handle),
    set_option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    set_property: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    get_property: unsafe extern "C" fn(Handle, *const c_char) -> *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    command: unsafe extern "C" fn(Handle, *const *const c_char) -> c_int,
    wait_event: unsafe extern "C" fn(Handle, f64) -> *mut RawEvent,
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
}

pub enum Event {
    None,
    Shutdown,
    Failed(String),
}

/// One mpv instance. libmpv is thread-safe, except that `wait_event` must only be
/// called from a single thread.
pub struct Mpv {
    handle: Handle,
    api: Api,
    _library: Library,
}

// SAFETY: the libmpv client API allows calls from any thread.
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

const LIBRARY_NAMES: &[&str] = if cfg!(target_os = "windows") {
    &["libmpv-2.dll"]
} else if cfg!(target_os = "macos") {
    &["libmpv.2.dylib", "libmpv.dylib"]
} else {
    &["libmpv.so.2", "libmpv.so"]
};

fn load_library() -> Result<Library, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("MOVIEBOX_LIBMPV") {
        candidates.push(path.into());
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
    {
        dirs.push(dir.join("../Frameworks"));
        dirs.push(dir);
    }
    if cfg!(debug_assertions) {
        dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("lib"));
    }
    for dir in dirs {
        candidates.extend(LIBRARY_NAMES.iter().map(|name| dir.join(name)));
    }
    candidates.retain(|path| path.is_file());
    // Fall back to the system loader's own search.
    candidates.extend(LIBRARY_NAMES.iter().map(PathBuf::from));

    for path in candidates {
        // SAFETY: loading libmpv runs only its standard library initializers.
        if let Ok(library) = unsafe { Library::new(&path) } {
            return Ok(library);
        }
    }
    Err("libmpv was not found. Install mpv's library or set MOVIEBOX_LIBMPV.".into())
}

fn cstring(value: &str) -> Result<CString, String> {
    CString::new(value).map_err(|_| "value contains a NUL byte".to_string())
}

impl Mpv {
    /// Creates an instance, applying `options` before initialization.
    pub fn new(options: &[(&str, String)]) -> Result<Self, String> {
        let library = load_library()?;
        // SAFETY: the signatures match mpv/client.h.
        let api = unsafe {
            macro_rules! symbol {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|e| format!("libmpv is missing {}: {e}", $name))?
                };
            }
            Api {
                create: symbol!("mpv_create"),
                initialize: symbol!("mpv_initialize"),
                destroy: symbol!("mpv_terminate_destroy"),
                set_option: symbol!("mpv_set_option_string"),
                set_property: symbol!("mpv_set_property_string"),
                get_property: symbol!("mpv_get_property_string"),
                free: symbol!("mpv_free"),
                command: symbol!("mpv_command"),
                wait_event: symbol!("mpv_wait_event"),
                error_string: symbol!("mpv_error_string"),
            }
        };
        // SAFETY: plain constructor; null is checked below.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("could not create the mpv instance".into());
        }
        let mpv = Self {
            handle,
            api,
            _library: library,
        };
        for (name, value) in options {
            let (c_name, c_value) = (cstring(name)?, cstring(value)?);
            // SAFETY: valid handle and NUL-terminated strings.
            let code = unsafe { (api.set_option)(handle, c_name.as_ptr(), c_value.as_ptr()) };
            if code < 0 {
                log::warn!("mpv rejected option {name}: {}", mpv.error(code));
            }
        }
        // SAFETY: valid, not yet initialized handle.
        let code = unsafe { (api.initialize)(handle) };
        if code < 0 {
            return Err(format!("mpv failed to start: {}", mpv.error(code)));
        }
        Ok(mpv)
    }

    fn error(&self, code: c_int) -> String {
        // SAFETY: mpv returns a static string for any code.
        unsafe { CStr::from_ptr((self.api.error_string)(code)) }
            .to_string_lossy()
            .into_owned()
    }

    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let owned = args
            .iter()
            .map(|a| cstring(a))
            .collect::<Result<Vec<_>, _>>()?;
        let mut pointers: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: a NULL-terminated array of strings that outlive the call.
        let code = unsafe { (self.api.command)(self.handle, pointers.as_ptr()) };
        if code < 0 {
            Err(self.error(code))
        } else {
            Ok(())
        }
    }

    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let (c_name, c_value) = (cstring(name)?, cstring(value)?);
        // SAFETY: valid handle and NUL-terminated strings.
        let code =
            unsafe { (self.api.set_property)(self.handle, c_name.as_ptr(), c_value.as_ptr()) };
        if code < 0 {
            Err(self.error(code))
        } else {
            Ok(())
        }
    }

    /// Reads a property as a string. Lists and maps come back as JSON.
    pub fn get(&self, name: &str) -> Option<String> {
        let c_name = cstring(name).ok()?;
        // SAFETY: the returned string is owned by us and released with mpv_free.
        unsafe {
            let raw = (self.api.get_property)(self.handle, c_name.as_ptr());
            if raw.is_null() {
                return None;
            }
            let value = CStr::from_ptr(raw).to_string_lossy().into_owned();
            (self.api.free)(raw.cast());
            Some(value)
        }
    }

    pub fn wait_event(&self, timeout_seconds: f64) -> Event {
        // SAFETY: the event stays valid until the next wait_event call on this
        // thread, and it is fully read before returning.
        unsafe {
            let event = &*(self.api.wait_event)(self.handle, timeout_seconds);
            match event.event_id {
                EVENT_SHUTDOWN => Event::Shutdown,
                EVENT_END_FILE if !event.data.is_null() => {
                    let end = &*event.data.cast::<RawEndFile>();
                    if end.reason == END_FILE_REASON_ERROR {
                        Event::Failed(self.error(end.error))
                    } else {
                        Event::None
                    }
                }
                _ => Event::None,
            }
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and not used after this.
        unsafe { (self.api.destroy)(self.handle) }
    }
}
