//! Exercise the actual Windows popup without recording, typing or touching the clipboard.
#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use inflect_windows::{BarState, Levels, RecordingBar, RecordingTrigger, Theme};
    use std::{io, ptr::null_mut, thread, time::Duration};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GUITHREADINFO, GetGUIThreadInfo, GetMessageW, MSG,
    };

    fn focus() -> io::Result<(HWND, HWND)> {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetGUIThreadInfo(0, &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.hwndFocus.is_null() {
            return Err(io::Error::other("No focused control"));
        }
        Ok((info.hwndActive, info.hwndFocus))
    }

    println!(
        "Focus a maximized Notepad text field within 5 seconds. Click the waveform, then Stop."
    );
    thread::sleep(Duration::from_secs(5));
    let before = focus()?;
    let mut bar = RecordingBar::new()?;
    let mut levels = Levels::default();
    for sample in [0.0, 0.04, 0.35, 0.12, 0.65, 0.22, 0.03, 0.0].repeat(4) {
        levels.push(sample);
    }
    bar.show(
        BarState::Recording {
            trigger: RecordingTrigger::Hold,
            seconds: 5,
            levels,
        },
        Theme::Light,
    )?;
    if focus()? != before {
        return Err(io::Error::other("Focus changed when showing the bar"));
    }
    loop {
        let mut msg = MSG::default();
        match unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } {
            -1 => return Err(io::Error::last_os_error()),
            0 => return Err(io::Error::other("Quit before Stop")),
            _ => {}
        }
        let stop = bar.handle_message(&msg)?;
        unsafe {
            DispatchMessageW(&msg);
        }
        if focus()? != before {
            return Err(io::Error::other("Active window or focused control changed"));
        }
        if stop {
            bar.hide();
            if focus()? != before {
                return Err(io::Error::other("Focus changed when hiding the bar"));
            }
            println!("Stop received. The same window and control kept focus.");
            return Ok(());
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("bar-focus needs Windows. Run bar-render for PNGs on this platform.");
}
