use anyhow::Result;

#[cfg(any(target_os = "macos", target_os = "ios"))]
const SERVICE: &str = "com.micheljelsma.mqttmonitor.gpui.broker";
#[cfg(any(target_os = "macos", target_os = "ios"))]
const FLUTTER_SERVICE: &str = "MQTT Monitor";
pub const FLUTTER_REFERENCE_PREFIX: &str = "flutter-keychain:";

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn read(reference: &str) -> Result<String> {
    use anyhow::Context as _;
    let (service, account) = reference
        .strip_prefix(FLUTTER_REFERENCE_PREFIX)
        .map_or((SERVICE, reference), |account| (FLUTTER_SERVICE, account));
    let bytes = security_framework::passwords::get_generic_password(service, account)
        .context("Could not read the broker password from Keychain. Re-enter it in Settings.")?;
    Ok(String::from_utf8(bytes)?)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn store(password: &str) -> Result<String> {
    use anyhow::Context as _;
    let reference = uuid::Uuid::new_v4().to_string();
    security_framework::passwords::set_generic_password(SERVICE, &reference, password.as_bytes())
        .context("Could not save the broker password to Keychain.")?;
    Ok(reference)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn delete(reference: &str) {
    if reference.starts_with(FLUTTER_REFERENCE_PREFIX) {
        // The Flutter installation still owns this item.
        return;
    }
    let _ = security_framework::passwords::delete_generic_password(SERVICE, reference);
}

#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
pub fn read(_: &str) -> Result<String> {
    anyhow::bail!("This profile uses a password stored in macOS Keychain.")
}

#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
pub fn store(_: &str) -> Result<String> {
    anyhow::bail!("Saving broker passwords requires macOS Keychain.")
}

#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
pub fn delete(_: &str) {}

#[cfg(windows)]
fn entry(reference: &str) -> Result<keyring::Entry> {
    anyhow::ensure!(
        !reference.starts_with(FLUTTER_REFERENCE_PREFIX),
        crate::i18n::tr(
            "Re-enter the broker password once in Settings after migrating from Flutter."
        )
    );
    Ok(keyring::Entry::new("MQTT Monitor", reference)?)
}

#[cfg(windows)]
pub fn read(reference: &str) -> Result<String> {
    Ok(entry(reference)?.get_password()?)
}

#[cfg(windows)]
pub fn store(password: &str) -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    entry(&id)?.set_password(password)?;
    Ok(id)
}

#[cfg(windows)]
pub fn delete(reference: &str) {
    if let Ok(credential) = entry(reference) {
        let _ = credential.delete_credential();
    }
}
