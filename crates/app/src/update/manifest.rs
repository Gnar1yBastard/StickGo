//! The signed description of a release, and the rules it has to pass.

use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;

// ============================================================================
//  PUBLIC KEY OF THE RELEASES
//  `scripts/make-update.py --init-key` prints the line to put here. While it is
//  empty the app never looks for updates. The private half stays in
//  ~/.stickgo-release on the developer's Mac and never enters the repository.
// ============================================================================
pub const PUBLIC_KEY: &str = "d8d927633aeebb15acd281b6e6760a6a9d98833c951ee20213a4b0e4afec604b";

/// Where `update.json` and `update.json.sig` of the newest release are.
pub const LATEST_URL: &str = "https://github.com/Gnar1yBastard/StickGo/releases/latest/download/";
/// Every installer the manifest names must be below this.
pub const DOWNLOAD_PREFIX: &str = "https://github.com/Gnar1yBastard/StickGo/releases/download/";
pub const RELEASE_PAGE: &str = "https://github.com/Gnar1yBastard/StickGo/releases/latest";

pub const MANIFEST_LIMIT: u64 = 64 * 1024;
pub const SIGNATURE_LIMIT: u64 = 1024;
pub const INSTALLER_LIMIT: u64 = 500 * 1024 * 1024;
const NOTES_LIMIT: usize = 300;

/// The entry of `platforms` this build installs.
pub const PLATFORM: &str = if cfg!(windows) {
    "windows-x64"
} else {
    "macos-arm64"
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Exactly `major.minor.patch`: the value ends up in file names.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            part.parse().ok().filter(|_| digits)
        });
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// A newer version this copy could install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub notes: String,
    pub url: String,
    pub sha256: [u8; 32],
    pub size: u64,
}

/// What a signed manifest is checked against.
#[derive(Debug, Clone)]
pub struct Trust {
    pub key: [u8; 32],
    pub prefix: String,
    pub current: Version,
}

pub fn hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim().as_bytes();
    if text.len() != N * 2 || !text.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut out = [0; N];
    for (byte, pair) in out.iter_mut().zip(text.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

/// Checks the signature over the exact bytes, and only then reads them.
/// `None`: nothing newer for this system.
pub fn read(manifest: &[u8], signature: &[u8], trust: &Trust) -> Result<Option<Release>, String> {
    let bad_signature = "подпись обновления не сходится";
    let key = VerifyingKey::from_bytes(&trust.key).map_err(|_| bad_signature)?;
    let signature = std::str::from_utf8(signature)
        .ok()
        .and_then(hex::<64>)
        .ok_or(bad_signature)?;
    key.verify_strict(manifest, &Signature::from_bytes(&signature))
        .map_err(|_| bad_signature)?;

    let broken = "описание обновления повреждено";
    let data: Value = serde_json::from_slice(manifest).map_err(|_| broken)?;
    if data["app"] != "StickGo" {
        return Err(broken.into());
    }
    let version = data["version"]
        .as_str()
        .and_then(Version::parse)
        .ok_or(broken)?;
    if version <= trust.current {
        return Ok(None);
    }
    let entry = &data["platforms"][PLATFORM];
    if entry.is_null() {
        return Ok(None);
    }
    let url = entry["url"].as_str().ok_or(broken)?;
    if !allowed_url(url, &trust.prefix) {
        return Err("обновление лежит по постороннему адресу".into());
    }
    let sha256 = entry["sha256"].as_str().and_then(hex::<32>).ok_or(broken)?;
    let size = entry["size"].as_u64().ok_or(broken)?;
    if size == 0 || size > INSTALLER_LIMIT {
        return Err("файл обновления слишком большой".into());
    }
    let notes = data["notes"].as_str().unwrap_or_default();
    Ok(Some(Release {
        version,
        notes: notes.trim().chars().take(NOTES_LIMIT).collect(),
        url: url.to_string(),
        sha256,
        size,
    }))
}

/// Below `prefix`, without anything a server could read as another place.
fn allowed_url(url: &str, prefix: &str) -> bool {
    url.strip_prefix(prefix).is_some_and(|rest| {
        rest.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
            && rest.split('/').all(|part| !matches!(part, "" | "." | ".."))
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    /// A throwaway key that exists only in the tests.
    pub fn key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    pub fn trust() -> Trust {
        Trust {
            key: key().verifying_key().to_bytes(),
            prefix: DOWNLOAD_PREFIX.into(),
            current: Version(1, 0, 1),
        }
    }

    pub fn manifest(version: &str, url: &str, size: u64, sha256: &str) -> Vec<u8> {
        let entry = serde_json::json!({ "url": url, "sha256": sha256, "size": size });
        serde_json::json!({
            "app": "StickGo",
            "version": version,
            "notes": "Исправления",
            "platforms": { "macos-arm64": entry, "windows-x64": entry },
        })
        .to_string()
        .into_bytes()
    }

    pub fn sign(body: &[u8]) -> Vec<u8> {
        let bytes = key().sign(body).to_bytes();
        let text: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!("{text}\n").into_bytes()
    }

    fn url(name: &str) -> String {
        format!("{DOWNLOAD_PREFIX}v1.0.2/{name}")
    }

    fn good(version: &str) -> Vec<u8> {
        manifest(version, &url("StickGo.dmg"), 10, &"ab".repeat(32))
    }

    fn check(body: &[u8]) -> Result<Option<Release>, String> {
        read(body, &sign(body), &trust())
    }

    #[test]
    fn a_signed_newer_version_is_accepted() {
        let release = check(&good("1.0.2")).unwrap().unwrap();
        assert_eq!(release.version, Version(1, 0, 2));
        assert_eq!(release.sha256, [0xab; 32]);
        assert_eq!(release.notes, "Исправления");
    }

    #[test]
    fn a_wrong_signature_is_refused() {
        let body = good("1.0.2");
        let other = SigningKey::from_bytes(&[8; 32]);
        let trust = Trust {
            key: other.verifying_key().to_bytes(),
            ..trust()
        };
        assert!(read(&body, &sign(&body), &trust).is_err());
        for signature in [b"".as_slice(), b"zz", &[b'0'; 128]] {
            assert!(read(&body, signature, &self::trust()).is_err());
        }
    }

    #[test]
    fn a_changed_manifest_is_refused() {
        let body = good("1.0.2");
        let signature = sign(&body);
        let changed = String::from_utf8(body.clone())
            .unwrap()
            .replace("1.0.2", "9.0.0");
        assert!(read(changed.as_bytes(), &signature, &trust()).is_err());
        // Even a space counts: the signature is over the exact bytes.
        let mut spaced = body;
        spaced.push(b' ');
        assert!(read(&spaced, &signature, &trust()).is_err());
    }

    #[test]
    fn an_older_or_equal_version_is_not_offered() {
        for version in ["1.0.1", "1.0.0", "0.9.9"] {
            assert_eq!(check(&good(version)), Ok(None), "{version}");
        }
        assert!(check(&good("1.0.10")).unwrap().is_some());
        for version in ["2", "1.0.2-beta", "1.0.+2", "1..2", "1.0.2.3"] {
            assert!(check(&good(version)).is_err(), "{version}");
        }
    }

    #[test]
    fn a_foreign_url_is_refused() {
        let base = DOWNLOAD_PREFIX.trim_end_matches("download/");
        for url in [
            "https://example.com/StickGo.dmg".to_string(),
            "http://github.com/Gnar1yBastard/StickGo/releases/download/v1/a".to_string(),
            "https://github.com/someone/StickGo/releases/download/v1/a".to_string(),
            format!("{DOWNLOAD_PREFIX}../../../../other/repo/releases/download/a"),
            format!("{DOWNLOAD_PREFIX}v1/%2e%2e/a"),
            format!("{DOWNLOAD_PREFIX}v1/a?x=1"),
            format!("{base}a"),
            DOWNLOAD_PREFIX.to_string(),
        ] {
            let body = manifest("1.0.2", &url, 10, &"ab".repeat(32));
            assert!(check(&body).is_err(), "{url}");
        }
    }

    #[test]
    fn an_oversized_file_is_refused() {
        for size in [0, INSTALLER_LIMIT + 1] {
            let body = manifest("1.0.2", &url("a.dmg"), size, &"ab".repeat(32));
            assert!(check(&body).is_err(), "{size}");
        }
    }

    #[test]
    fn the_key_in_the_code_is_empty_or_valid() {
        if !PUBLIC_KEY.is_empty() {
            let bytes = hex::<32>(PUBLIC_KEY).expect("64 hex digits");
            VerifyingKey::from_bytes(&bytes).expect("an ed25519 key");
        }
    }
}
