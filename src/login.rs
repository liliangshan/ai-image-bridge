//! The OS owns login registration; never restore it from an imported profile.
use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
};

pub fn instance(dir: &Path) -> io::Result<File> {
    let builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        let mut builder = builder;
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
        builder
    };
    if let Err(e) = builder.create(dir) {
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(e);
        }
    }
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("instance.lock"))?;
    file.try_lock()?;
    Ok(file)
}
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Registration {
    Off,
    On,
    Approval,
}
type ResultState = Result<Registration, &'static str>;
fn change(
    mut service: impl FnMut(Option<bool>) -> ResultState,
    value: Option<bool>,
) -> ResultState {
    let current = service(None)?;
    let Some(want) = value else {
        return Ok(current);
    };
    if (current != Registration::Off) == want {
        return Ok(current);
    }
    let result = service(value);
    let actual = service(None)?;
    if (want && actual == Registration::Approval)
        || actual
            == if want {
                Registration::On
            } else {
                Registration::Off
            }
    {
        return Ok(actual);
    }
    Err(result.err().unwrap_or("denied"))
}
#[tauri::command]
pub async fn login_item(value: Option<bool>) -> ResultState {
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = SERIAL.lock().await;
    change(platform, value)
}
#[cfg(target_os = "macos")]
fn platform(value: Option<bool>) -> ResultState {
    unsafe extern "C" {
        fn bridge_login(action: i32) -> i32;
    }
    // The native shim accepts a scalar only and never retains caller data.
    match unsafe { bridge_login(value.map_or(-1, i32::from)) } {
        0 => Ok(Registration::Off),
        1 => Ok(Registration::On),
        2 => Ok(Registration::Approval),
        _ => Err("unavailable"),
    }
}
#[cfg(not(any(target_os = "macos", windows)))]
fn platform(_: Option<bool>) -> ResultState {
    Err("unavailable")
}

#[cfg(windows)]
fn platform(value: Option<bool>) -> ResultState {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
        RegKey,
    };
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "com.liliangshan.aiimagebridge";
    let exe = std::env::current_exe().map_err(|_| "unavailable")?;
    let command = format!("\"{}\"", exe.to_str().ok_or("unavailable")?);
    if command.encode_utf16().count() > 260 {
        return Err("unavailable");
    }
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let key = match user.open_subkey_with_flags(
        RUN,
        KEY_QUERY_VALUE | if value.is_some() { KEY_SET_VALUE } else { 0 },
    ) {
        Ok(key) => key,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if value != Some(true) {
                return Ok(Registration::Off);
            }
            user.create_subkey(RUN).map_err(|_| "denied")?.0
        }
        Err(_) => return Err("denied"),
    };
    let registered = match key.get_value::<String, _>(NAME) {
        Ok(found) if found == command => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        _ => return Err("unavailable"),
    };
    match value {
        Some(true) if !registered => key.set_value(NAME, &command).map_err(|_| "denied")?,
        Some(false) if registered => key.delete_value(NAME).map_err(|_| "denied")?,
        _ => {
            return Ok(if registered {
                Registration::On
            } else {
                Registration::Off
            })
        }
    }
    platform(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_is_opt_in_and_reversible() {
        let mut state = Registration::Off;
        let mut writes = 0;
        let mut fake = |v: Option<bool>| {
            if let Some(on) = v {
                writes += 1;
                state = if on {
                    Registration::On
                } else {
                    Registration::Off
                }
            }
            Ok(state)
        };
        for (request, want) in [
            (None, Registration::Off),
            (Some(true), Registration::On),
            (Some(true), Registration::On),
            (None, Registration::On),
            (Some(false), Registration::Off),
        ] {
            assert_eq!(change(&mut fake, request), Ok(want))
        }
        assert_eq!(writes, 2);
    }
    #[test]
    fn refusal_and_pending_approval() {
        for (before, want) in [(Registration::Off, true), (Registration::On, false)] {
            assert!(change(
                |v| if v.is_some() {
                    Err("denied")
                } else {
                    Ok(before)
                },
                Some(want)
            )
            .is_err());
            assert!(change(|_| Ok(before), Some(want)).is_err());
        }
        let mut state = Registration::Off;
        assert_eq!(
            change(
                |v| {
                    if v.is_some() {
                        state = Registration::Approval
                    }
                    Ok(state)
                },
                Some(true)
            ),
            Ok(Registration::Approval)
        );
    }
    #[test]
    fn duplicate_launch_and_relaunch() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("app");
        let first = instance(&dir).unwrap();
        assert!(instance(&dir).is_err());
        drop(first);
        assert!(instance(&dir).is_ok());
    }
}
