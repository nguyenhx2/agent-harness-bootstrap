//! Text to the clipboard through the system's own tool, on a thread of its own, and whether that
//! worked. No crate, so the app holds no clipboard and no window handle for it.

/// Put `text` on the clipboard, then tell `done` whether a tool took it.
#[cfg(not(test))]
pub fn put(text: String, done: impl FnOnce(bool) + Send + 'static) {
    std::thread::spawn(move || {
        let ok = write(&text);
        if !ok {
            hv_core::log::error("no clipboard tool took the text");
        }
        done(ok);
    });
}

/// A test never touches the clipboard of whoever runs it.
#[cfg(test)]
pub fn put(text: String, done: impl FnOnce(bool) + Send + 'static) {
    let ok = !fake::BROKEN.with(std::cell::Cell::get);
    if ok {
        fake::TEXT.with(|t| *t.borrow_mut() = text);
    }
    done(ok);
}

/// The clipboard of the tests: what was put on it, and whether it takes anything.
#[cfg(test)]
pub mod fake {
    use std::cell::{Cell, RefCell};
    thread_local! {
        pub static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
        pub static BROKEN: Cell<bool> = const { Cell::new(false) };
    }
}

/// The text goes in on standard input, never on a command line.
#[cfg_attr(test, allow(dead_code))]
fn write(text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let tools: &[(&str, &[&str])] = if cfg!(windows) {
        &[("clip.exe", &[])]
    } else if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else {
        &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"]), ("xsel", &["--clipboard", "--input"])]
    };
    tools.iter().any(|(prog, args)| {
        let mut c = Command::new(prog);
        c.args(*args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        let Ok(mut child) = c.spawn() else { return false };
        let sent = child.stdin.take().is_none_or(|mut input| input.write_all(&bytes(text)).is_ok());
        child.wait().is_ok_and(|s| s.success()) && sent
    })
}

/// clip.exe reads the console code page unless it is given UTF-16 with a BOM.
fn bytes(text: &str) -> Vec<u8> {
    if cfg!(windows) {
        [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(|u| u.to_le_bytes())).collect()
    } else {
        text.as_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn japanese_and_line_ends_reach_the_tool_whole() {
        let text = "直す\n- `a`\n";
        let b = super::bytes(text);
        let back = if cfg!(windows) {
            assert_eq!(b[..2], [0xFF, 0xFE]);
            String::from_utf16(&b[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
        } else {
            String::from_utf8(b).unwrap()
        };
        assert_eq!(back, text);
    }
}
