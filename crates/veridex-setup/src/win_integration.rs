//! Windows shell shortcut, HKCU uninstall registry, and self-cleanup helpers.

use std::path::PathBuf;

/// Default per-user install directory (`%LOCALAPPDATA%\Programs\VERIDEX`).
pub fn default_install_dir() -> PathBuf {
    if let Some(base) = directories::BaseDirs::new() {
        return base.data_local_dir().join("Programs").join("VERIDEX");
    }
    PathBuf::from(r"C:\VERIDEX")
}

/// Default per-user app data directory (`%LOCALAPPDATA%\Veridex\VERIDEX\data`).
pub fn default_user_data_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("com", "Veridex", "VERIDEX")
        .map(|p| p.data_local_dir().to_path_buf())
}

pub fn desktop_shortcut_path() -> Option<PathBuf> {
    directories::UserDirs::new().and_then(|u| u.desktop_dir().map(|d| d.join("VERIDEX.lnk")))
}

pub fn start_menu_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| {
        b.data_dir()
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("VERIDEX")
    })
}

#[cfg(windows)]
pub mod imp {
    use std::os::windows::process::CommandExt;
    use std::path::Path;

    use windows::core::{Interface, HSTRING};
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\VERIDEX";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn create_shortcut(
        lnk_path: &Path,
        target_exe: &Path,
        working_dir: &Path,
        args: &str,
        description: &str,
    ) -> Result<(), String> {
        if let Some(parent) = lnk_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let need_uninit = hr.is_ok();
            let result = (|| -> Result<(), String> {
                let shell_link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| format!("IShellLinkW 생성 실패: {e}"))?;
                shell_link
                    .SetPath(&HSTRING::from(target_exe.as_os_str()))
                    .map_err(|e| e.to_string())?;
                shell_link
                    .SetWorkingDirectory(&HSTRING::from(working_dir.as_os_str()))
                    .map_err(|e| e.to_string())?;
                if !args.is_empty() {
                    shell_link
                        .SetArguments(&HSTRING::from(args))
                        .map_err(|e| e.to_string())?;
                }
                if !description.is_empty() {
                    shell_link
                        .SetDescription(&HSTRING::from(description))
                        .map_err(|e| e.to_string())?;
                }
                let persist: IPersistFile = shell_link
                    .cast()
                    .map_err(|e| format!("IPersistFile 변환 실패: {e}"))?;
                persist
                    .Save(&HSTRING::from(lnk_path.as_os_str()), true)
                    .map_err(|e| format!("바로가기 저장 실패: {e}"))?;
                Ok(())
            })();
            if need_uninit {
                CoUninitialize();
            }
            result
        }
    }

    pub fn register_uninstall_entry(
        install_dir: &Path,
        version: &str,
        size_kb: u32,
    ) -> Result<(), String> {
        let exe_path = install_dir.join("veridex.exe");
        let uninstall_exe = install_dir.join("uninstall.exe");
        let uninstall_cmd = format!(
            "\"{}\" --uninstall --dir \"{}\"",
            uninstall_exe.display(),
            install_dir.display()
        );
        let quiet_cmd = format!(
            "\"{}\" --uninstall --silent --dir \"{}\"",
            uninstall_exe.display(),
            install_dir.display()
        );

        unsafe {
            let mut hkey = HKEY::default();
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(UNINSTALL_KEY),
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            );
            if status.is_err() {
                return Err(format!("레지스트리 키 생성 실패: {status:?}"));
            }

            let res = (|| -> Result<(), String> {
                set_sz(hkey, "DisplayName", "VERIDEX — 명함·인물 기록 원장")?;
                set_sz(hkey, "DisplayVersion", version)?;
                set_sz(hkey, "Publisher", "Seongyoon Hwang")?;
                set_sz(hkey, "InstallLocation", &install_dir.display().to_string())?;
                set_sz(hkey, "DisplayIcon", &exe_path.display().to_string())?;
                set_sz(hkey, "UninstallString", &uninstall_cmd)?;
                set_sz(hkey, "QuietUninstallString", &quiet_cmd)?;
                set_dword(hkey, "EstimatedSize", size_kb)?;
                set_dword(hkey, "NoModify", 1)?;
                set_dword(hkey, "NoRepair", 1)?;
                Ok(())
            })();

            let _ = RegCloseKey(hkey);
            res
        }
    }

    pub fn unregister_uninstall_entry() -> Result<(), String> {
        unsafe {
            let status = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY));
            if status.is_err() && status != ERROR_FILE_NOT_FOUND {
                return Err(format!("레지스트리 제거 실패: {status:?}"));
            }
        }
        Ok(())
    }

    pub fn remove_shortcuts() {
        if let Some(desktop_lnk) = super::desktop_shortcut_path() {
            let _ = std::fs::remove_file(desktop_lnk);
        }
        if let Some(menu_dir) = super::start_menu_dir() {
            let _ = std::fs::remove_dir_all(menu_dir);
        }
    }

    pub fn schedule_self_delete(uninstall_exe: &Path, install_dir: &Path) {
        let cmd = format!(
            "ping 127.0.0.1 -n 3 >nul & del /f /q \"{}\" & rmdir \"{}\"",
            uninstall_exe.display(),
            install_dir.display()
        );
        let _ = std::process::Command::new("cmd.exe")
            .args(["/C", &cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }

    unsafe fn set_sz(hkey: HKEY, name: &str, value: &str) -> Result<(), String> {
        let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
        let status = RegSetValueExW(hkey, &HSTRING::from(name), 0, REG_SZ, Some(bytes));
        if status.is_err() {
            return Err(format!("레지스트리 값 쓰기 실패 ({name}): {status:?}"));
        }
        Ok(())
    }

    unsafe fn set_dword(hkey: HKEY, name: &str, value: u32) -> Result<(), String> {
        let bytes = value.to_le_bytes();
        let status = RegSetValueExW(hkey, &HSTRING::from(name), 0, REG_DWORD, Some(&bytes));
        if status.is_err() {
            return Err(format!("레지스트리 DWORD 쓰기 실패 ({name}): {status:?}"));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub mod imp {
    use std::path::Path;

    pub fn create_shortcut(
        _lnk_path: &Path,
        _target_exe: &Path,
        _working_dir: &Path,
        _args: &str,
        _description: &str,
    ) -> Result<(), String> {
        Ok(())
    }

    pub fn register_uninstall_entry(
        _install_dir: &Path,
        _version: &str,
        _size_kb: u32,
    ) -> Result<(), String> {
        Ok(())
    }

    pub fn unregister_uninstall_entry() -> Result<(), String> {
        Ok(())
    }

    pub fn remove_shortcuts() {}

    pub fn schedule_self_delete(_uninstall_exe: &Path, _install_dir: &Path) {}
}

pub use imp::{
    create_shortcut, register_uninstall_entry, remove_shortcuts, schedule_self_delete,
    unregister_uninstall_entry,
};
