//! Read-only bridge for v1 and early Rust broker profiles.
use anyhow::Result;

pub fn read(reference: &str) -> Result<String> {
    let valid = match reference.strip_prefix(FLUTTER_REFERENCE_PREFIX) {
        Some(account) => {
            account.starts_with("mqtt-monitor.broker.") && account.ends_with(".password")
        }
        None => uuid::Uuid::parse_str(reference).is_ok(),
    };
    anyhow::ensure!(valid, "Invalid MQTT password reference");
    read_legacy(reference)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
const SERVICE: &str = "com.micheljelsma.mqttmonitor.gpui.broker";
#[cfg(any(target_os = "macos", target_os = "ios"))]
const FLUTTER_SERVICE: &str = "MQTT Monitor";
pub const FLUTTER_REFERENCE_PREFIX: &str = "flutter-keychain:";

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn read_legacy(reference: &str) -> Result<String> {
    use anyhow::Context as _;
    let (service, account) = reference
        .strip_prefix(FLUTTER_REFERENCE_PREFIX)
        .map_or((SERVICE, reference), |account| (FLUTTER_SERVICE, account));
    let bytes = security_framework::passwords::get_generic_password(service, account)
        .context("Could not read the broker password from Keychain. Re-enter it in Settings.")?;
    Ok(String::from_utf8(bytes)?)
}

#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
fn read_legacy(_: &str) -> Result<String> {
    anyhow::bail!("This profile uses a password stored in macOS Keychain.")
}

#[cfg(windows)]
fn entry(reference: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("MQTT Monitor", reference)?)
}

#[cfg(windows)]
fn read_legacy(reference: &str) -> Result<String> {
    let saved = entry(reference)?;
    match saved.get_password() {
        Ok(value) => Ok(value),
        Err(keyring::Error::NoEntry) if reference.starts_with(FLUTTER_REFERENCE_PREFIX) => {
            let legacy = &reference[FLUTTER_REFERENCE_PREFIX.len()..];
            let appdata = crate::flutter_migration::windows_appdata()?;
            let password = windows_flutter_password(&appdata, legacy).map_err(|_| {
                anyhow::anyhow!(crate::i18n::tr(
                    "Re-enter the broker password once in Settings after migrating from Flutter."
                ))
            })?;
            Ok(password)
        }
        Err(error) => Err(error.into()),
    }
}

// AppDataDirectory.configure() changed Flutter's support directory. Only
// use the older path when there is no store in the configured directory.
#[cfg(windows)]
fn windows_flutter_password(appdata: &std::path::Path, reference: &str) -> Result<String> {
    const FILE: &str = "flutter_secure_storage.dat";
    let configured = appdata.join("MQTT-Monitor").join(FILE);
    if configured.try_exists()? {
        return flutter_password(&configured, reference);
    }
    flutter_password(
        &crate::flutter_migration::windows_flutter_dir(appdata).join(FILE),
        reference,
    )
}

// Flutter 1.1.1 uses flutter_secure_storage_windows 4.1.0, a user-scoped
// DPAPI-protected JSON object. Only resolve this app's broker references.
#[cfg(windows)]
fn flutter_password(path: &std::path::Path, reference: &str) -> Result<String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;
    anyhow::ensure!(
        reference.starts_with("mqtt-monitor.broker.") && reference.ends_with(".password"),
        "Invalid MQTT reference"
    );
    anyhow::ensure!(
        path.metadata()?.len() <= 16 * 1024 * 1024,
        "Unexpected storage size"
    );
    let mut bytes = std::fs::read(path)?;
    let blob = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: bytes outlives the call. DPAPI owns the output allocation until
    // we release it with LocalFree, including on malformed JSON.
    unsafe {
        if CryptUnprotectData(
            &blob,
            null_mut(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        ) == 0
            || out.pbData.is_null()
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let decoded = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let value = serde_json::from_slice::<std::collections::BTreeMap<&str, String>>(decoded)
            .ok()
            .and_then(|mut data| data.remove(reference));
        decoded.zeroize();
        LocalFree(out.pbData.cast());
        value.ok_or_else(|| anyhow::anyhow!("No saved MQTT password"))
    }
}

#[test]
#[cfg(windows)]
fn windows_migration_preserves_the_original_store() {
    use std::ptr::null;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData},
    };
    let mut json =
        br#"{"mqtt-monitor.broker.YQ==.password":"example","unrelated":"ignore"}"#.to_vec();
    let input = CRYPT_INTEGER_BLOB {
        cbData: json.len() as u32,
        pbData: json.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let folder = tempfile::tempdir().unwrap();
    let appdata = folder.path();
    let support = appdata.join("MQTT-Monitor");
    let original = crate::flutter_migration::windows_flutter_dir(appdata);
    std::fs::create_dir_all(&support).unwrap();
    std::fs::create_dir_all(&original).unwrap();
    let file = support.join("flutter_secure_storage.dat");
    let fallback = original.join("flutter_secure_storage.dat");
    // SAFETY: synthetic input lives through the call and we free the returned allocation.
    let encrypted = unsafe {
        assert_ne!(
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output
            ),
            0
        );
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        result
    };
    let reference = "mqtt-monitor.broker.YQ==.password";
    std::fs::write(&fallback, &encrypted).unwrap();
    assert_eq!(
        windows_flutter_password(appdata, reference).unwrap(),
        "example"
    );
    std::fs::write(&fallback, b"stale").unwrap();
    std::fs::write(&file, &encrypted).unwrap();
    assert_eq!(
        windows_flutter_password(appdata, reference).unwrap(),
        "example"
    );
    assert_eq!(std::fs::read(fallback).unwrap(), b"stale");
    assert!(flutter_password(&file, "unrelated").is_err());
    assert_eq!(std::fs::read(file).unwrap(), encrypted);
}
