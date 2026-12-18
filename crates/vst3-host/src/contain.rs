#[cfg(seh_guard)]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};

    unsafe extern "C" {
        fn openpt_contain_install();
        fn openpt_contain_wait();
        fn openpt_contained(i: i32, code: *mut u32, offset: *mut u64, path: *mut u16, len: u32) -> i32;
        fn openpt_module_crashed(addr: *const c_void) -> i32;
    }

    static TAKEN: AtomicUsize = AtomicUsize::new(0);

    fn contained(i: usize) -> Option<(String, u32, u64)> {
        let (mut code, mut offset, mut path) = (0, 0, [0u16; 1024]);
        let n = unsafe { openpt_contained(i32::try_from(i).ok()?, &mut code, &mut offset, path.as_mut_ptr(), 1024) };
        let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
        let path = String::from_utf16_lossy(path.get(..n)?);
        let name = std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned())?;
        Some((name, code, offset))
    }

    pub fn install() {
        static WATCH: std::sync::Once = std::sync::Once::new();
        unsafe { openpt_contain_install() };
        WATCH.call_once(|| {
            let watch = || {
                let mut seen = 0;
                loop {
                    unsafe { openpt_contain_wait() };
                    while let Some((name, code, offset)) = contained(seen) {
                        seen += 1;
                        log::error!("{name} crashed in one of its own threads (exception {code:#010x} at +{offset:#x}); that thread was stopped");
                    }
                    crate::wake_ui();
                }
            };
            let _ = std::thread::Builder::new().name("plugin-crashes".into()).spawn(watch);
        });
    }

    pub fn take() -> Vec<String> {
        let mut out = Vec::new();
        while let Some((name, ..)) = contained(TAKEN.load(Ordering::Relaxed)) {
            TAKEN.fetch_add(1, Ordering::Relaxed);
            out.push(name);
        }
        out.dedup();
        out
    }

    pub fn any() -> bool {
        contained(0).is_some()
    }

    pub(crate) fn module_crashed(addr: *const c_void) -> bool {
        unsafe { openpt_module_crashed(addr) != 0 }
    }

    pub fn end_process() {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    }
}

#[cfg(not(seh_guard))]
mod imp {
    pub fn install() {}

    pub fn take() -> Vec<String> {
        Vec::new()
    }

    pub fn any() -> bool {
        false
    }

    pub(crate) fn module_crashed(_: *const std::ffi::c_void) -> bool {
        false
    }

    pub fn end_process() {}
}

pub(crate) use imp::module_crashed;
pub use imp::{any, end_process, install, take};

#[cfg(all(test, seh_guard))]
mod tests {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *const c_void;
        fn GetProcAddress(module: *const c_void, name: *const std::ffi::c_char) -> *const c_void;
        fn CreateThread(attr: *const c_void, stack: usize, start: *const c_void, arg: usize, flags: u32, id: *mut u32) -> *const c_void;
        fn WaitForSingleObject(handle: *const c_void, ms: u32) -> u32;
    }

    #[test]
    fn a_crash_in_a_plugin_thread_stops_that_thread_only() {
        let dir = std::env::temp_dir().join(format!("openpt-contain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Broken.vst3");
        let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        std::fs::copy(system.join("msvcrt.dll"), &file).unwrap();
        let wide: Vec<u16> = file.to_string_lossy().encode_utf16().chain([0]).collect();
        super::install();
        assert!(!super::any());
        unsafe {
            let module = LoadLibraryW(wide.as_ptr());
            assert!(!module.is_null());
            let strlen = GetProcAddress(module, c"strlen".as_ptr());
            assert!(!strlen.is_null() && !super::module_crashed(strlen));
            let thread = CreateThread(std::ptr::null(), 0, strlen, 1, 0, std::ptr::null_mut());
            assert_eq!(WaitForSingleObject(thread, 10_000), 0);
            assert!(super::module_crashed(strlen));
            assert!(!super::module_crashed(super::any as *const c_void));
        }
        assert!(super::any());
        assert_eq!(super::take(), ["Broken"]);
        assert!(super::take().is_empty());
    }
}
