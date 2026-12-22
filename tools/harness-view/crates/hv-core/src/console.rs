//! Who is looking at this process's console window: the two programs behave differently when a
//! person double-clicked them and nothing they print would stay on screen.

/// Windows opened this console for this process alone: it was double-clicked in Explorer (or
/// started from the Run box), and the window closes the moment it exits. Never true elsewhere.
pub fn own_console() -> bool {
    #[cfg(windows)]
    {
        let mut ids = [0u32; 2];
        // SAFETY: the buffer is as long as the length passed. 0 means there is no console.
        unsafe { windows_sys::Win32::System::Console::GetConsoleProcessList(ids.as_mut_ptr(), 2) == 1 }
    }
    #[cfg(not(windows))]
    false
}
