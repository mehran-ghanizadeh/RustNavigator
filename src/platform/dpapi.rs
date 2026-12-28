use base64::Engine;

/// Windows DPAPI (CurrentUser) encryption for proxy passwords stored in settings.json.
#[cfg(windows)]
pub fn protect(plain: &str) -> String {
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};

    if plain.is_empty() {
        return String::new();
    }
    let mut input_bytes = plain.as_bytes().to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: input_bytes.len() as u32,
        pbData: input_bytes.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = CryptProtectData(
            &in_blob,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            0,
            &mut out_blob,
        );
        if ok.is_err() || out_blob.pbData.is_null() {
            return String::new();
        }
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let encoded = base64::engine::general_purpose::STANDARD.encode(slice);
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            out_blob.pbData as *mut _,
        )));
        encoded
    }
}

/// Windows DPAPI (CurrentUser) decryption for proxy passwords stored in settings.json.
#[cfg(windows)]
pub fn unprotect(protected_b64: &str) -> String {
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};

    if protected_b64.is_empty() {
        return String::new();
    }
    let Ok(mut raw) = base64::engine::general_purpose::STANDARD.decode(protected_b64) else {
        return String::new();
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: raw.len() as u32,
        pbData: raw.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = CryptUnprotectData(&in_blob, None, None, None, None, 0, &mut out_blob);
        if ok.is_err() || out_blob.pbData.is_null() {
            return String::new();
        }
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let text = String::from_utf8(slice.to_vec()).unwrap_or_default();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            out_blob.pbData as *mut _,
        )));
        text
    }
}

#[cfg(not(windows))]
pub fn protect(plain: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(plain.as_bytes())
}

#[cfg(not(windows))]
pub fn unprotect(protected_b64: &str) -> String {
    base64::engine::general_purpose::STANDARD
        .decode(protected_b64)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default()
}
