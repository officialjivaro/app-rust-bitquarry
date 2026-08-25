use std::io;

const TARGET: &str = "Jivaro.BitQuarry.Proxy";
// RFC 1929 encodes the SOCKS5 username and password lengths in one byte.
const MAX_SECRET_BYTES: usize = u8::MAX as usize;

pub fn read_proxy_password() -> io::Result<Option<String>> {
    let password = platform::read(TARGET)?;
    if password
        .as_deref()
        .is_some_and(|secret| !valid_secret(secret))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "stored proxy password is invalid",
        ));
    }
    Ok(password)
}

pub fn write_proxy_password(password: &str) -> io::Result<()> {
    if !valid_secret(password) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "proxy password is too long or contains control characters",
        ));
    }
    platform::write(TARGET, password)
}

fn valid_secret(password: &str) -> bool {
    password.len() <= MAX_SECRET_BYTES && !password.chars().any(char::is_control)
}

pub fn delete_proxy_password() -> io::Result<()> {
    platform::delete(TARGET)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptResult {
    Saved,
    Cleared,
    Cancelled,
}

pub fn prompt_proxy_password(username: &str) -> io::Result<PromptResult> {
    platform::prompt(TARGET, username)
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::io;
    use std::ptr;
    use std::slice;

    use windows_sys::Win32::Foundation::{
        ERROR_CANCELLED, ERROR_NOT_FOUND, GetLastError, NO_ERROR,
    };
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CREDUI_FLAGS_ALWAYS_SHOW_UI,
        CREDUI_FLAGS_DO_NOT_PERSIST, CREDUI_FLAGS_GENERIC_CREDENTIALS, CREDUI_FLAGS_KEEP_USERNAME,
        CredDeleteW, CredFree, CredReadW, CredUIPromptForCredentialsW, CredWriteW,
    };
    use zeroize::{Zeroize, Zeroizing};

    use super::PromptResult;

    pub fn read(target: &str) -> io::Result<Option<String>> {
        let target = wide(target);
        let mut raw = ptr::null_mut::<CREDENTIALW>();
        // SAFETY: target is NUL-terminated and raw points to writable storage
        // for the API-owned credential pointer.
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) } == 0 {
            // SAFETY: GetLastError is read immediately after the failed call.
            let code = unsafe { GetLastError() };
            return if code == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err(io::Error::from_raw_os_error(code as i32))
            };
        }
        let guard = CredentialGuard(raw);
        // SAFETY: a successful CredReadW returns a valid CREDENTIALW allocation
        // whose blob remains live until the guard calls CredFree.
        let credential = unsafe { &*guard.0 };
        let bytes = if credential.CredentialBlobSize == 0 {
            &[][..]
        } else {
            // SAFETY: CredentialBlobSize describes the API-owned blob.
            unsafe {
                slice::from_raw_parts(
                    credential.CredentialBlob,
                    credential.CredentialBlobSize as usize,
                )
            }
        };
        String::from_utf8(bytes.to_vec()).map(Some).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "stored proxy password is invalid",
            )
        })
    }

    pub fn write(target: &str, password: &str) -> io::Result<()> {
        let mut target = wide(target);
        let mut username = wide("BitQuarry proxy");
        let mut blob = Zeroizing::new(password.as_bytes().to_vec());
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: username.as_mut_ptr(),
            ..CREDENTIALW::default()
        };
        // SAFETY: all pointers reference live buffers for this synchronous call.
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn delete(target: &str) -> io::Result<()> {
        let target = wide(target);
        // SAFETY: target is a valid NUL-terminated UTF-16 string.
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            // SAFETY: GetLastError is read immediately after the failed call.
            let code = unsafe { GetLastError() };
            if code != ERROR_NOT_FOUND {
                return Err(io::Error::from_raw_os_error(code as i32));
            }
        }
        Ok(())
    }

    pub fn prompt(target: &str, username: &str) -> io::Result<PromptResult> {
        let target = wide(target);
        let mut username = wide(username);
        username.resize(514, 0);
        let mut password = Zeroizing::new(vec![0_u16; 514]);
        let result = unsafe {
            // SAFETY: all buffers are writable and sized as declared; a null
            // UI descriptor asks Windows to use its standard credential dialog.
            CredUIPromptForCredentialsW(
                ptr::null(),
                target.as_ptr(),
                ptr::null(),
                0,
                username.as_mut_ptr(),
                username.len() as u32,
                password.as_mut_ptr(),
                password.len() as u32,
                ptr::null_mut(),
                CREDUI_FLAGS_GENERIC_CREDENTIALS
                    | CREDUI_FLAGS_ALWAYS_SHOW_UI
                    | CREDUI_FLAGS_DO_NOT_PERSIST
                    | CREDUI_FLAGS_KEEP_USERNAME,
            )
        };
        if result == ERROR_CANCELLED {
            return Ok(PromptResult::Cancelled);
        }
        if result != NO_ERROR {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let length = password
            .iter()
            .position(|character| *character == 0)
            .unwrap_or(password.len());
        let secret = Zeroizing::new(
            String::from_utf16(&password[..length])
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "password is invalid"))?,
        );
        if secret.is_empty() {
            delete(super::TARGET)?;
            Ok(PromptResult::Cleared)
        } else {
            super::write_proxy_password(&secret)?;
            Ok(PromptResult::Saved)
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct CredentialGuard(*mut CREDENTIALW);

    impl Drop for CredentialGuard {
        fn drop(&mut self) {
            // SAFETY: the pointer was returned by CredReadW, its blob is live,
            // and both are released exactly once after the secret is cleared.
            unsafe {
                let credential = &mut *self.0;
                if !credential.CredentialBlob.is_null() && credential.CredentialBlobSize > 0 {
                    slice::from_raw_parts_mut(
                        credential.CredentialBlob,
                        credential.CredentialBlobSize as usize,
                    )
                    .zeroize();
                }
                CredFree(self.0.cast::<c_void>());
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::io;

    fn unsupported() -> io::Error {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows Credential Manager is unavailable on this platform",
        )
    }

    pub fn read(_target: &str) -> io::Result<Option<String>> {
        Err(unsupported())
    }

    pub fn write(_target: &str, _password: &str) -> io::Result<()> {
        Err(unsupported())
    }

    pub fn delete(_target: &str) -> io::Result<()> {
        Err(unsupported())
    }

    pub fn prompt(_target: &str, _username: &str) -> io::Result<super::PromptResult> {
        Err(unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_SECRET_BYTES, write_proxy_password};

    #[test]
    fn rejects_oversized_secrets_before_platform_storage() {
        let secret = "x".repeat(MAX_SECRET_BYTES + 1);
        assert_eq!(
            write_proxy_password(&secret).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
    }
}
