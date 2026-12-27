//! Things only this user on this computer may read.
use windows::core::*;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::*;

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}
fn take(b: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    unsafe {
        let v = if b.pbData.is_null() { vec![] } else { std::slice::from_raw_parts(b.pbData, b.cbData as usize).to_vec() };
        let _ = LocalFree(Some(HLOCAL(b.pbData as _)));
        v
    }
}
pub fn protect(b: &[u8]) -> Result<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptProtectData(&blob(b), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)? };
    Ok(take(out))
}
/// Fails for anybody else, and on any other computer.
pub fn reveal(b: &[u8]) -> Result<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptUnprotectData(&blob(b), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)? };
    Ok(take(out))
}
/// 32 bytes nobody can guess, in hexadecimal letters.
pub fn new_key() -> Option<String> {
    let mut b = [0u8; 32];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok().then(|| b.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        let key = new_key().unwrap();
        assert!(key.len() == 64 && key != new_key().unwrap());
        let kept = protect(key.as_bytes()).unwrap();
        assert!(!kept.windows(8).any(|w| w == &key.as_bytes()[..8]));
        assert_eq!(reveal(&kept).unwrap(), key.as_bytes());
        assert!(reveal(b"nonsense").is_err());
    }
}
