//! Windows' list of installed apps after a self-update. The installer writes the version it laid
//! down there (`DisplayVersion`) and the updater replaces the files without it, so the list would
//! name the first version for ever.
//!
//! Only the entry of our own installer, and only when it is about this folder: a portable copy, or
//! one unpacked somewhere else, changes nothing. The list is for people. Nothing here reads it to
//! decide anything, the installer neither (it compares the `VERSION` file and writes the entry
//! again), and a failure is one line in the log.

use std::path::Path;

/// The installer's `AppId` (packaging/windows/harness-view.iss), as Inno Setup names its entry.
#[cfg(any(windows, test))]
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{9C41E5E9-1055-4781-8A85-0F11CA5D89F6}_is1";

/// Say `version` in the entry of the copy in `install`, if the installer put that copy there.
pub fn follow(install: &Path, version: &str) {
    #[cfg(windows)]
    match registry::follow(install, version) {
        Ok(true) => crate::log::log(format!("update: Windows lists version {version} now")),
        Ok(false) => {}
        Err(e) => crate::log::warn(format!("update: Windows' list of apps keeps its older version: {e}")),
    }
    #[cfg(not(windows))]
    let _ = (install, version);
}

#[cfg(windows)]
pub mod registry {
    use super::ENTRY;
    use std::io::{Error, ErrorKind, Result};
    use std::path::Path;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn done(code: u32) -> Result<()> {
        if code == ERROR_SUCCESS { Ok(()) } else { Err(Error::from_raw_os_error(code as i32)) }
    }

    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: opened by this module and closed once.
            unsafe { RegCloseKey(self.0) };
        }
    }

    impl Key {
        fn text(&self, name: &str) -> Result<String> {
            let mut buf = vec![0u16; 1024];
            let mut bytes = (buf.len() * 2) as u32;
            // SAFETY: the buffer is `bytes` long, and RRF_RT_REG_SZ makes the answer end in a zero.
            done(unsafe {
                RegGetValueW(self.0, std::ptr::null(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes)
            })?;
            let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            Ok(String::from_utf16_lossy(&buf[..end]))
        }

        fn set_text(&self, name: &str, value: &str) -> Result<()> {
            let v = wide(value);
            // SAFETY: `v` is that many bytes, its final zero included.
            done(unsafe { RegSetValueExW(self.0, wide(name).as_ptr(), 0, REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32) })
        }
    }

    /// Where the entry is looked for: the user's own registry. In a test build a private one that a
    /// test loaded from a file, or none: no test reads or writes the real one.
    #[cfg(not(any(test, feature = "testkit")))]
    fn root() -> Option<HKEY> {
        Some(HKEY_CURRENT_USER)
    }
    #[cfg(any(test, feature = "testkit"))]
    use private::root;

    fn entry(root: HKEY) -> Result<Option<Key>> {
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: both pointers are valid for the call; the key is closed by `Key`.
        match done(unsafe { RegOpenKeyExW(root, wide(ENTRY).as_ptr(), 0, KEY_QUERY_VALUE | KEY_SET_VALUE, &mut key) }) {
            Ok(()) => Ok(Some(Key(key))),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// True when the entry said another version. False: it is right, or not about this copy.
    pub(super) fn follow(install: &Path, version: &str) -> Result<bool> {
        if install.join(crate::paths::PORTABLE_MARKER).exists() {
            return Ok(false);
        }
        let Some(key) = root().map(entry).transpose()?.flatten() else { return Ok(false) };
        let listed = key.text("InstallLocation")?;
        // Not there any more, or another folder: not this copy.
        if Path::new(&listed).canonicalize().ok() != Some(install.canonicalize()?) {
            return Ok(false);
        }
        if key.text("DisplayVersion").is_ok_and(|v| v == version) {
            return Ok(false);
        }
        key.set_text("DisplayVersion", version)?;
        Ok(true)
    }

    /// A registry of its own for a test: a hive in a file of its sandbox, seen by no other process.
    #[cfg(any(test, feature = "testkit"))]
    pub mod private {
        use super::*;
        use std::sync::atomic::{AtomicPtr, Ordering};

        static ROOT: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

        pub(super) fn root() -> Option<HKEY> {
            let p = ROOT.load(Ordering::SeqCst);
            (!p.is_null()).then_some(p)
        }

        /// The entry the installer would have written for a copy in `install`.
        pub struct Listed(Key);

        impl Listed {
            /// Hold a sandbox while it lives: the root is one for the process.
            pub fn new(file: &Path, install: &Path, version: &str) -> Listed {
                let (mut hive, mut key): (HKEY, HKEY) = (std::ptr::null_mut(), std::ptr::null_mut());
                let path = wide(&file.to_string_lossy());
                // SAFETY: valid pointers; both keys are closed by `Key`.
                done(unsafe { RegLoadAppKeyW(path.as_ptr(), &mut hive, KEY_ALL_ACCESS, 0, 0) }).expect("a private registry");
                let hive = Key(hive);
                // SAFETY: as above.
                done(unsafe { RegCreateKeyW(hive.0, wide(ENTRY).as_ptr(), &mut key) }).expect("the entry");
                let key = Key(key);
                key.set_text("InstallLocation", &format!("{}\\", crate::paths::shown(install))).expect("InstallLocation");
                key.set_text("DisplayVersion", version).expect("DisplayVersion");
                ROOT.store(hive.0, Ordering::SeqCst);
                Listed(hive)
            }

            pub fn version(&self) -> String {
                entry(self.0.0).expect("open").expect("there").text("DisplayVersion").expect("DisplayVersion")
            }

            pub fn move_to(&self, install: &Path) {
                entry(self.0.0).expect("open").expect("there").set_text("InstallLocation", &install.to_string_lossy()).expect("InstallLocation");
            }
        }

        impl Drop for Listed {
            fn drop(&mut self) {
                ROOT.store(std::ptr::null_mut(), Ordering::SeqCst);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_entry_is_the_one_the_installer_writes() {
        let iss = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/windows/harness-view.iss")).unwrap();
        // The first brace is doubled there: Inno Setup reads a single one as a constant.
        let id = iss.lines().find_map(|l| l.trim().strip_prefix("AppId={")).unwrap();
        assert!(super::ENTRY.ends_with(&format!(r"\{id}_is1")), "{id}");
    }

    #[cfg(windows)]
    #[test]
    fn only_the_entry_about_this_folder_follows_and_never_for_a_portable_copy() {
        use super::{follow, registry::private::Listed};
        let sb = crate::testkit::Sandbox::new();
        let (mine, other) = (sb.dir.join("Mine"), sb.dir.join("other"));
        for d in [&mine, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        let list = Listed::new(&sb.dir.join("hive"), &mine, "2.0.0");
        follow(&other, "2.0.2");
        assert_eq!(list.version(), "2.0.0", "a copy in another folder changed the entry");
        // The same folder in another spelling.
        follow(&sb.dir.join("other").join("..").join("MINE"), "2.0.2");
        assert_eq!(list.version(), "2.0.2");
        follow(&mine, "2.0.0");
        assert_eq!(list.version(), "2.0.0", "a rollback is not followed");
        std::fs::write(mine.join(crate::paths::PORTABLE_MARKER), "").unwrap();
        follow(&mine, "2.0.2");
        assert_eq!(list.version(), "2.0.0", "a portable copy changed the entry");
        std::fs::remove_file(mine.join(crate::paths::PORTABLE_MARKER)).unwrap();
        list.move_to(&sb.dir.join("gone"));
        follow(&mine, "2.0.2");
        assert_eq!(list.version(), "2.0.0");
        // Without an entry there is nothing to do, and nothing is made.
        drop(list);
        follow(&mine, "2.0.2");
    }
}
