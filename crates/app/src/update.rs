//! Auto-update: check the latest GitHub release, download the prebuilt
//! `x86_64-linux` archive, verify its SHA-256 and replace the running binary.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use overlayrics_core::protocol::UpdateStatus;
use serde_json::Value;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_API: &str =
    "https://api.github.com/repos/Matheotaku4/Overlayrics/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/Matheotaku4/Overlayrics/releases";
const DOWNLOAD_BASE: &str = "https://github.com/Matheotaku4/Overlayrics/releases/download";
/// Delay between two automatic checks (6 hours).
pub const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const USER_AGENT: &str = concat!("overlayrics/", env!("CARGO_PKG_VERSION"));
const MAX_SUMS_BYTES: u64 = 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TAR_BYTES: u64 = 128 * 1024 * 1024;

/// Information about the latest published GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub html_url: String,
    pub notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub sha256_url: String,
}

/// Result of an asynchronous update task, sent back to the event loop.
#[derive(Debug, Clone)]
pub enum UpdateEvent {
    CheckFinished(Result<ReleaseInfo, String>),
    InstallFinished(Result<String, String>),
}

/// Initial update status for the running version.
pub fn initial_status() -> UpdateStatus {
    UpdateStatus {
        current_version: CURRENT_VERSION.to_string(),
        ..UpdateStatus::default()
    }
}

/// Remove the `" (deleted)"` suffix that Linux adds to `/proc/self/exe`
/// after the executable was replaced by a rename.
fn strip_deleted(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_suffix(" (deleted)") {
        Some(base) if !base.is_empty() => PathBuf::from(base),
        _ => path.to_path_buf(),
    }
}

/// Absolute path of the running executable, captured once at daemon start so
/// it stays valid after the updater replaces the file on disk.
pub fn exe_path() -> PathBuf {
    match std::env::current_exe() {
        Ok(p) => {
            let p = strip_deleted(&p);
            std::fs::canonicalize(&p).unwrap_or(p)
        }
        Err(_) => PathBuf::new(),
    }
}

/// Seconds since the Unix epoch.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Parse `v0.2.0`, `0.2.0-rc1` or `1.2` into a comparable `(major, minor, patch)`.
pub fn parse_version(input: &str) -> Option<(u64, u64, u64)> {
    let s = input.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next().unwrap_or(s);
    let mut it = core.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().unwrap_or("0").parse().ok()?;
    let patch = it.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// True when `latest` is strictly newer than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Parse the GitHub `releases/latest` payload. Picks the `overlayrics-*-x86_64-linux.tar.gz`
/// archive and the `SHA256SUMS` asset.
pub fn parse_release(json: &Value) -> Result<ReleaseInfo, String> {
    if json.get("draft").and_then(Value::as_bool) == Some(true) {
        return Err("la dernière release est un brouillon".into());
    }
    let tag = json
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("champ tag_name absent de la réponse GitHub")?
        .to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let html_url = json
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    let notes = json
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let assets = json
        .get("assets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut asset: Option<(String, String)> = None;
    let mut sums: Option<String> = None;
    for a in &assets {
        let name = a.get("name").and_then(Value::as_str).unwrap_or("");
        let url = a
            .get("browser_download_url")
            .and_then(Value::as_str)
            .unwrap_or("");
        if url.is_empty() {
            continue;
        }
        if name == "SHA256SUMS" && sums.is_none() {
            sums = Some(url.to_string());
        } else if name.starts_with("overlayrics-")
            && name.ends_with("-x86_64-linux.tar.gz")
            && asset.is_none()
        {
            asset = Some((name.to_string(), url.to_string()));
        }
    }
    let (asset_name, asset_url) =
        asset.ok_or("archive overlayrics-*-x86_64-linux.tar.gz absente de la release")?;
    let sha256_url = sums.unwrap_or_else(|| format!("{DOWNLOAD_BASE}/{tag}/SHA256SUMS"));
    Ok(ReleaseInfo {
        tag,
        version,
        html_url,
        notes,
        asset_name,
        asset_url,
        sha256_url,
    })
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("client HTTP : {e}"))
}

/// Fetch the latest release metadata from the GitHub API.
pub async fn fetch_latest() -> Result<ReleaseInfo, String> {
    let client = http_client()?;
    let resp = client
        .get(RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("GitHub injoignable : {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!(
            "GitHub a répondu {} ({})",
            status.as_u16(),
            status.canonical_reason().unwrap_or("erreur")
        ));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("réponse GitHub illisible : {e}"))?;
    parse_release(&json)
}

async fn fetch_bytes(
    client: &reqwest::Client,
    url: &str,
    limit: u64,
    what: &str,
) -> Result<Vec<u8>, String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("{what} : {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("{what} : HTTP {}", status.as_u16()));
    }
    if let Some(len) = resp.content_length() {
        if len > limit {
            return Err(format!("{what} : fichier trop volumineux ({len} octets)"));
        }
    }
    let bytes = resp.bytes().await.map_err(|e| format!("{what} : {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{what} : fichier trop volumineux"));
    }
    Ok(bytes.to_vec())
}

/// Download, verify and install `info` over `exe`. `exe` must be the path
/// captured at daemon start (see [`exe_path`]): calling `current_exe()` after
/// a previous installation would return a `" (deleted)"` path.
pub async fn install(info: &ReleaseInfo, exe: &Path) -> Result<String, String> {
    let client = http_client()?;
    let sums = fetch_bytes(
        &client,
        &info.sha256_url,
        MAX_SUMS_BYTES,
        "téléchargement de SHA256SUMS",
    )
    .await?;
    let sums_text = String::from_utf8_lossy(&sums);
    let expected = parse_sha256sums(&sums_text, &info.asset_name).ok_or_else(|| {
        format!(
            "empreinte SHA-256 absente de SHA256SUMS pour {}",
            info.asset_name
        )
    })?;
    let archive = fetch_bytes(
        &client,
        &info.asset_url,
        MAX_ARCHIVE_BYTES,
        "téléchargement de l'archive",
    )
    .await?;
    let actual = sha256_hex(&archive);
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(format!(
            "empreinte SHA-256 invalide (attendu {expected}, obtenu {actual})"
        ));
    }
    if exe.as_os_str().is_empty() {
        return Err("chemin de l'exécutable introuvable".into());
    }
    let binary = extract_binary_from_tar_gz(&archive, "overlayrics")?;
    replace_binary(exe, &binary)?;
    Ok(format!(
        "Overlayrics {} installé dans {} ; redémarrez le démon pour l'utiliser.",
        info.version,
        exe.display()
    ))
}

/// Write `binary` next to `dest` then rename it over `dest`, so a crash never
/// leaves a half-written executable. Works while `dest` is running.
pub fn replace_binary(dest: &Path, binary: &[u8]) -> Result<(), String> {
    if binary.len() < 4 || &binary[..4] != b"\x7fELF" {
        return Err("le fichier téléchargé n'est pas un exécutable ELF".into());
    }
    let dir = dest.parent().ok_or("dossier de l'exécutable introuvable")?;
    let tmp: PathBuf = dir.join(format!(".overlayrics-update-{}.tmp", std::process::id()));
    let res = (|| -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(binary)?;
        f.sync_all()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        std::fs::rename(&tmp, dest)?;
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            return Err(format!(
                "droits insuffisants pour remplacer {} ; installez la mise à jour avec votre gestionnaire de paquets ou relancez depuis un dossier accessible en écriture",
                dest.display()
            ));
        }
        return Err(format!(
            "remplacement de {} impossible : {e}",
            dest.display()
        ));
    }
    Ok(())
}

fn tar_field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn tar_name(header: &[u8]) -> String {
    let name = tar_field(&header[0..100]);
    let prefix = tar_field(&header[345..500]);
    if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    }
}

fn tar_size(field: &[u8]) -> Option<usize> {
    if field.first().is_some_and(|b| b & 0x80 != 0) {
        // GNU base-256 size.
        let mut v: usize = 0;
        for b in &field[1..] {
            v = v.checked_mul(256)?.checked_add(*b as usize)?;
        }
        return Some(v);
    }
    let s = tar_field(field);
    if s.is_empty() {
        return Some(0);
    }
    usize::from_str_radix(&s, 8).ok()
}

/// Return the contents of the regular file whose basename is `wanted` inside
/// an uncompressed tar archive.
pub fn find_tar_entry(tar: &[u8], wanted: &str) -> Option<Vec<u8>> {
    let mut off = 0usize;
    while off + 512 <= tar.len() {
        let header = &tar[off..off + 512];
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let name = tar_name(header);
        let size = tar_size(&header[124..136])?;
        let typeflag = header[156];
        let data_start = off + 512;
        let data_end = data_start.checked_add(size)?;
        if data_end > tar.len() {
            return None;
        }
        let is_regular = typeflag == b'0' || typeflag == 0;
        let base = name.rsplit('/').next().unwrap_or(&name);
        if is_regular && base == wanted {
            return Some(tar[data_start..data_end].to_vec());
        }
        off = data_end + ((512 - (size % 512)) % 512);
    }
    None
}

/// Decompress a `.tar.gz` archive and extract the ELF file `wanted`.
pub fn extract_binary_from_tar_gz(archive: &[u8], wanted: &str) -> Result<Vec<u8>, String> {
    let mut decoder = flate2::read::GzDecoder::new(archive);
    let mut tar = Vec::new();
    decoder
        .by_ref()
        .take(MAX_TAR_BYTES + 1)
        .read_to_end(&mut tar)
        .map_err(|e| format!("archive .tar.gz illisible : {e}"))?;
    if tar.len() as u64 > MAX_TAR_BYTES {
        return Err("archive .tar.gz trop volumineuse".into());
    }
    let data = find_tar_entry(&tar, wanted)
        .ok_or_else(|| format!("l'archive ne contient pas le binaire « {wanted} »"))?;
    if data.len() < 4 || &data[..4] != b"\x7fELF" {
        return Err("le binaire extrait n'est pas un exécutable ELF".into());
    }
    Ok(data)
}

/// Find the SHA-256 checksum of `asset` in a `sha256sum`-style file
/// (`<hex>  <name>` or `<hex> *<name>`).
pub fn parse_sha256sums(text: &str, asset: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        let name = name.trim_start_matches('*');
        let base = name.rsplit('/').next().unwrap_or(name);
        if base == asset && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 (FIPS 180-4) of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Lowercase hexadecimal SHA-256 of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(64);
    for b in sha256(data) {
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("0.3.0-rc1"), Some((0, 3, 0)));
        assert!(parse_version("abc").is_none());
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("n'importe quoi", "0.2.0"));
    }

    #[test]
    fn deleted_suffix_is_stripped_from_exe_path() {
        assert_eq!(
            strip_deleted(Path::new("/home/user/.local/bin/overlayrics (deleted)")),
            PathBuf::from("/home/user/.local/bin/overlayrics")
        );
        assert_eq!(
            strip_deleted(Path::new("/home/user/.local/bin/overlayrics")),
            PathBuf::from("/home/user/.local/bin/overlayrics")
        );
        assert_eq!(
            strip_deleted(Path::new(" (deleted)")),
            PathBuf::from(" (deleted)")
        );
        // The current executable path is absolute and never ends with the suffix.
        let exe = exe_path();
        assert!(exe.is_absolute(), "{exe:?}");
        assert!(!exe.to_string_lossy().ends_with(" (deleted)"));
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn sha256sums_parsing() {
        let text = "aaaa  overlayrics-v0.1.0-x86_64-linux.tar.gz\n\
                    bbbb *other.tar.gz\n\
                    ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  overlayrics-v0.2.0-x86_64-linux.tar.gz\n";
        assert_eq!(
            parse_sha256sums(text, "overlayrics-v0.2.0-x86_64-linux.tar.gz").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(parse_sha256sums(text, "missing.tar.gz"), None);
        // Only valid 64-char hex digests are accepted.
        assert_eq!(
            parse_sha256sums(
                "aaaa  overlayrics-v0.1.0-x86_64-linux.tar.gz\n",
                "overlayrics-v0.1.0-x86_64-linux.tar.gz"
            ),
            None
        );
    }

    #[test]
    fn release_json_parsing() {
        let json: Value = serde_json::from_str(
            r#"{
                "tag_name": "v0.2.0",
                "html_url": "https://github.com/Matheotaku4/Overlayrics/releases/tag/v0.2.0",
                "body": "Notes de version",
                "draft": false,
                "assets": [
                    {"name": "SHA256SUMS", "browser_download_url": "https://example.test/SHA256SUMS"},
                    {"name": "overlayrics-v0.2.0-x86_64-linux.tar.gz", "browser_download_url": "https://example.test/archive.tar.gz"},
                    {"name": "notes.txt", "browser_download_url": "https://example.test/notes.txt"}
                ]
            }"#,
        )
        .unwrap();
        let info = parse_release(&json).unwrap();
        assert_eq!(info.tag, "v0.2.0");
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.notes, "Notes de version");
        assert_eq!(info.asset_name, "overlayrics-v0.2.0-x86_64-linux.tar.gz");
        assert_eq!(info.asset_url, "https://example.test/archive.tar.gz");
        assert_eq!(info.sha256_url, "https://example.test/SHA256SUMS");

        // Missing archive → explicit error.
        let bad: Value = serde_json::from_str(r#"{"tag_name":"v0.2.0","assets":[]}"#).unwrap();
        assert!(parse_release(&bad).is_err());
        // Missing SHA256SUMS asset → constructed download URL.
        let no_sums: Value = serde_json::from_str(
            r#"{"tag_name":"v0.2.0","assets":[{"name":"overlayrics-v0.2.0-x86_64-linux.tar.gz","browser_download_url":"https://example.test/a.tar.gz"}]}"#,
        )
        .unwrap();
        let info = parse_release(&no_sums).unwrap();
        assert_eq!(
            info.sha256_url,
            "https://github.com/Matheotaku4/Overlayrics/releases/download/v0.2.0/SHA256SUMS"
        );
    }

    fn tar_header(name: &str, size: usize, typeflag: u8) -> [u8; 512] {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..108].copy_from_slice(b"0000755\0");
        h[108..116].copy_from_slice(b"0000000\0");
        h[116..124].copy_from_slice(b"0000000\0");
        let size_field = format!("{:011o}\0", size);
        h[124..136].copy_from_slice(size_field.as_bytes());
        h[136..148].copy_from_slice(b"00000000000\0");
        h[148..156].copy_from_slice(b"        ");
        h[156] = typeflag;
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        let chk = format!("{:06o}\0 ", sum);
        h[148..156].copy_from_slice(chk.as_bytes());
        h
    }

    fn gzip(data: &[u8]) -> Vec<u8> {
        use flate2::write::GzEncoder;
        use std::io::Write;
        let mut enc = GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn tar_gz_extraction_finds_the_binary() {
        let elf = b"\x7fELF\x02\x01\x01\x00hello-binary";
        let mut tar = Vec::new();
        for (name, data, flag) in [
            ("overlayrics-v0.2.0-x86_64-linux/", &b""[..], b'5'),
            (
                "overlayrics-v0.2.0-x86_64-linux/README.md",
                &b"readme"[..],
                b'0',
            ),
            (
                "overlayrics-v0.2.0-x86_64-linux/overlayrics",
                &elf[..],
                b'0',
            ),
        ] {
            tar.extend_from_slice(&tar_header(name, data.len(), flag));
            tar.extend_from_slice(data);
            let pad = (512 - (data.len() % 512)) % 512;
            tar.extend(std::iter::repeat_n(0u8, pad));
        }
        tar.extend_from_slice(&[0u8; 1024]);
        let gz = gzip(&tar);
        let out = extract_binary_from_tar_gz(&gz, "overlayrics").unwrap();
        assert_eq!(out, elf);
        assert!(extract_binary_from_tar_gz(&gz, "missing").is_err());

        // A non-ELF payload is rejected.
        let mut bad = Vec::new();
        bad.extend_from_slice(&tar_header("dir/overlayrics", 6, b'0'));
        bad.extend_from_slice(b"script");
        bad.extend_from_slice(&[0u8; 506 + 1024]);
        assert!(extract_binary_from_tar_gz(&gzip(&bad), "overlayrics").is_err());
    }

    #[test]
    fn replace_binary_is_atomic_and_checks_elf() {
        let dir = std::env::temp_dir().join(format!("overlayrics-upd-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("overlayrics");
        std::fs::write(&dest, b"old").unwrap();
        assert!(replace_binary(&dest, b"not-elf").is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"old");
        let new = b"\x7fELFnew-binary";
        replace_binary(&dest, new).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), new);
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
        // No temporary file is left behind.
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert_eq!(left.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
