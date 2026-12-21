#![allow(unsafe_code)]

mod common;

#[cfg(not(windows))]
fn main() {
    let _ = common::fixture_dir;
}

#[cfg(windows)]
fn main() {
    use openpt_vst3_host::keyhook::{self, Held, KeyEvent, PadKey};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, FindWindowExW, GW_CHILD, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SetCursor, WM_KEYDOWN,
        WM_KEYUP, WS_CHILD,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn post(w: HWND, vk: u16, extra: u32) -> Vec<KeyEvent> {
        unsafe {
            PostMessageW(w, WM_KEYDOWN, usize::from(vk), (1 | extra) as isize);
            PostMessageW(w, WM_KEYDOWN, usize::from(vk), (1 | extra | 1 << 30) as isize);
            PostMessageW(w, WM_KEYUP, usize::from(vk), (1 | extra | 3 << 30) as i32 as isize);
        }
        openpt_vst3_host::pump_plugin_messages();
        keyhook::drain()
    }

    keyhook::install();
    let dir = common::fixture_dir();
    let gain = openpt_vst3_host::scan_paths(&[dir.to_path_buf()]).into_iter().find(|d| d.name == "Fixture Gain").expect("fixture").id;
    let mut p = openpt_vst3_host::instantiate_plugin(&gain).expect("instantiate");
    let mut ed = openpt_dsp::Plugin::editor(&mut p).expect("editor handle");
    ed.open().expect("open");

    let class = wide("OpenPTVst3Editor");
    let mut top: HWND = std::ptr::null_mut();
    loop {
        top = unsafe { FindWindowExW(std::ptr::null_mut(), top, class.as_ptr(), std::ptr::null()) };
        assert!(!top.is_null(), "editor window");
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(top, &mut pid) };
        if pid == std::process::id() {
            break;
        }
    }
    let content = unsafe { GetWindow(top, GW_CHILD) };
    unsafe { SetCursor(std::ptr::null_mut()) };
    openpt_vst3_host::pump_plugin_messages();
    keyhook::drain();

    let held = Held::default();
    assert_eq!(post(content, 0x20, 0), [KeyEvent::Plugin { vk: 0x20, held }], "space in the plug-in, once despite the repeat");
    assert_eq!(post(top, 0x52, 0), [KeyEvent::Plugin { vk: 0x52, held }], "a letter");
    let pad = |key| [KeyEvent::Pad { key, down: true, held }, KeyEvent::Pad { key, down: false, held }];
    let enter = 1 << 24;
    assert_eq!(post(content, 0x0D, enter), pad(PadKey::Enter), "keypad enter with no value being typed");
    assert_eq!(post(content, 0x6A, 0), pad(PadKey::Star), "keypad star");
    for k in [0x31, 0x63, 0x6D, 0x6E, 0xBC, 0xBD, 0xBE] {
        assert!(post(content, k, 0).is_empty(), "a value goes to the plug-in: {k:#x}");
    }
    assert!(post(content, 0x4B, 0).is_empty(), "the unit after a value");
    assert_eq!(post(content, 0x20, 0), [KeyEvent::Plugin { vk: 0x20, held }], "space still plays");
    assert!(post(content, 0x0D, enter).is_empty(), "keypad enter confirms the value");
    assert_eq!(post(content, 0x4B, 0), [KeyEvent::Plugin { vk: 0x4B, held }], "letters are shortcuts again");
    assert!(post(content, 0x1B, 0).is_empty(), "escape stays in the plug-in");
    let edit = unsafe {
        CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            std::ptr::null(),
            WS_CHILD,
            0,
            0,
            50,
            20,
            content,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!edit.is_null());
    assert!(post(edit, 0x20, 0).is_empty(), "a text field keeps its keys");

    assert!(unsafe { IsWindowVisible(top) } != 0);
    openpt_vst3_host::hold_editors(true);
    assert!(unsafe { IsWindowVisible(top) } == 0 && ed.is_open(), "out of the way but still open");
    openpt_vst3_host::hold_editors(false);
    assert!(unsafe { IsWindowVisible(top) } != 0, "back after the dialog");
    ed.close();
    println!("editor_keys: ok");
}
