use super::*;
use ring::signature::{ED25519, UnparsedPublicKey};

pub(super) const PIN: Option<&str> = option_env!("LUFFY_UPDATE_KEY_HEX");

#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signature: String,
}

fn hex<const N: usize>(s: &str) -> Result<[u8; N]> {
    ensure!(s.len() == N * 2 && s.is_ascii(), "Invalid hex length");
    let mut out = [0; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)?;
    }
    Ok(out)
}

pub(super) fn accepts(channel: ReleaseChannel, tag: &str, preview: bool) -> bool {
    let Some(v) = parse_semver(tag) else {
        return false;
    };
    if v.pre.is_empty() && !preview {
        return true;
    }
    channel == ReleaseChannel::Dev
        || (channel == ReleaseChannel::Rc && v.pre.split('.').next() == Some("rc"))
}

fn verify(bytes: &[u8], pin: &str, channel: ReleaseChannel) -> Result<ReleaseManifest> {
    let envelope: Envelope = serde_json::from_slice(bytes)?;
    UnparsedPublicKey::new(&ED25519, hex::<32>(pin)?)
        .verify(
            envelope.payload.as_bytes(),
            &hex::<64>(&envelope.signature)?,
        )
        .map_err(|_| anyhow!("Invalid release signature"))?;
    let manifest: ReleaseManifest = serde_json::from_str(&envelope.payload)?;
    let v = parse_semver(&manifest.version).context("Malformed version")?;
    let declared = match manifest.channel.as_str() {
        "stable" => ReleaseChannel::Stable,
        "rc" => ReleaseChannel::Rc,
        "dev" => ReleaseChannel::Dev,
        _ => bail!("Unknown manifest channel"),
    };
    ensure!(
        manifest.schema_version == 1
            && !manifest.version.starts_with(['v', 'V'])
            && accepts(channel, &manifest.version, !v.pre.is_empty())
            && (channel == ReleaseChannel::Dev
                || channel == declared
                || declared == ReleaseChannel::Stable)
            && (declared == ReleaseChannel::Stable) == v.pre.is_empty()
            && accepts(declared, &manifest.version, !v.pre.is_empty()),
        "Manifest channel or schema mismatch"
    );
    hex::<20>(&manifest.commit)?;
    ensure!(
        manifest.min_compatible_version.is_empty()
            || (parse_semver(&manifest.min_compatible_version).is_some()
                && !is_newer(CURRENT_VERSION, &manifest.min_compatible_version)),
        "Launcher upgrade required"
    );
    let mut paths = std::collections::HashSet::new();
    let mut remaining = MAX_RELEASE_ZIP;
    for f in &manifest.files {
        let path = allowed_release_entry(&f.path).context("Disallowed manifest file")?;
        ensure!(
            paths.insert(path.to_string_lossy().to_ascii_lowercase())
                && !matches!(
                    f.path.as_str(),
                    "larp.exe" | "vodka.exe" | "vodka-launcher.exe"
                )
                && path.to_string_lossy().replace('\\', "/") == f.path,
            "Duplicate or invalid path"
        );
        ensure!(
            (1..=remaining.min(MAX_RELEASE_MEMBER)).contains(&f.size),
            "Invalid file size"
        );
        remaining -= f.size;
        hex::<32>(&f.sha256)?;
        let url = reqwest::Url::parse(f.url.as_deref().context("Missing download URL")?)?;
        ensure!(
            url.scheme() == "https" && url.username().is_empty() && url.password().is_none(),
            "Expected HTTPS"
        );
    }
    ensure!(
        paths.contains("luffy.exe") && paths.contains("luffy.launcher.exe"),
        "Incomplete release"
    );
    Ok(manifest)
}

fn fetch(url: &str, channel: ReleaseChannel) -> Result<ReleaseManifest> {
    let key = PIN.context("No maintainer key configured")?;
    let mut data = Vec::new();
    http_client(Duration::from_secs(20))?
        .get(url)
        .send()?
        .error_for_status()?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= 1024 * 1024, "Manifest too large");
    verify(&data, key, channel)
}

fn matches_file(root: &Path, f: &ManifestFileEntry) -> Result<bool> {
    let path = root.join(&f.path);
    let Some(m) = install::metadata(&path)? else {
        return Ok(false);
    };
    Ok(m.is_file() && m.len() == f.size && file_sha256(&path)?.eq_ignore_ascii_case(&f.sha256))
}

fn attach(
    mut info: UpdateInfo,
    manifest: ReleaseManifest,
    root: Option<&Path>,
) -> Result<UpdateInfo> {
    ensure!(
        manifest.version == info.latest_version,
        "Manifest version does not match the release"
    );
    let mut total = 0;
    for file in &manifest.files {
        if !root.is_some_and(|r| matches_file(r, file).unwrap_or(false)) {
            total += file.size;
        }
    }
    info.asset_size = Some(total);
    if !manifest.notes.is_empty() {
        info.notes.clone_from(&manifest.notes);
    }
    info.manifest = Some(manifest);
    Ok(info)
}

pub(super) fn resolve(
    info: UpdateInfo,
    root: Option<&Path>,
    channel: ReleaseChannel,
) -> Result<UpdateInfo> {
    if PIN.is_none() {
        return Ok(info);
    }
    let m = fetch(
        info.asset_url
            .as_deref()
            .context("Missing signed manifest")?,
        channel,
    )?;
    attach(info, m, root)
}

pub(super) fn provider(
    url: &str,
    root: Option<&Path>,
    channel: ReleaseChannel,
) -> Result<UpdateInfo> {
    let m = fetch(url, channel)?;
    attach(
        UpdateInfo {
            current_version: CURRENT_VERSION.into(),
            update_available: is_newer(CURRENT_VERSION, &m.version),
            latest_version: m.version.clone(),
            release_name: format!("Luffy v{}", m.version),
            release_url: format!("https://github.com/{REPO}/releases"),
            notes: String::new(),
            asset_url: None,
            asset_size: None,
            checksums_url: None,
            source: "Signed provider".into(),
            manifest: None,
        },
        m,
        root,
    )
}

fn validate_file(file: &ManifestFileEntry, data: &[u8]) -> Result<()> {
    ensure!(
        data.len() as u64 == file.size && hex::<32>(&file.sha256)?[..] == Sha256::digest(data)[..],
        "File failed integrity check: {}",
        file.path
    );
    Ok(())
}

fn resume_offset(status: u16, range: Option<&str>, offset: u64, size: u64) -> Result<u64> {
    if status == 200 {
        return Ok(0);
    }
    ensure!(
        status == 206
            && offset > 0
            && offset < size
            && range == Some(format!("bytes {offset}-{}/{size}", size - 1).as_str()),
        "Invalid resume response"
    );
    Ok(offset)
}

fn download(
    client: &Client,
    f: &ManifestFileEntry,
    root: &Path,
    mut progress: impl FnMut(u64),
) -> Result<Vec<u8>> {
    let partial = root.join(format!(".luffy-{}.part", f.sha256));
    let mut data = Vec::new();
    if let Some(meta) = install::metadata(&partial)? {
        ensure!(meta.is_file(), "Invalid partial file");
        if meta.len() < f.size {
            File::open(&partial)?.take(f.size).read_to_end(&mut data)?;
        }
    }
    let mut request = client.get(f.url.as_deref().context("Missing URL")?);
    if !data.is_empty() {
        request = request.header("Range", format!("bytes={}-", data.len()));
    }
    let mut response = request.send()?.error_for_status()?;
    let offset = resume_offset(
        response.status().as_u16(),
        response
            .headers()
            .get("Content-Range")
            .and_then(|s| s.to_str().ok()),
        data.len() as u64,
        f.size,
    )?;
    data.truncate(offset as usize);
    let mut buf = [0u8; 65536];
    let mut last = Instant::now();
    while data.len() as u64 <= f.size {
        match response.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
        if last.elapsed() >= Duration::from_millis(100) {
            progress(data.len() as u64);
            last = Instant::now();
        }
    }
    if (data.len() as u64) < f.size {
        let mut tmp = NamedTempFile::new_in(root)?;
        tmp.write_all(&data)?;
        tmp.persist(&partial)?;
        bail!("Interrupted download. Retry to resume.");
    }
    if partial.try_exists()? {
        fs::remove_file(partial)?;
    }
    validate_file(f, &data)?;
    Ok(data)
}

pub(super) fn package(
    client: &Client,
    manifest: &ReleaseManifest,
    root: &Path,
    mut progress: impl FnMut(u64),
) -> Result<install::Package> {
    let mut result = install::Package {
        entries: Vec::new(),
        launcher: None,
        vodka: true,
    };
    let mut done = 0;
    for f in &manifest.files {
        let data = if matches_file(root, f)? {
            let mut bytes = Vec::new();
            File::open(root.join(&f.path))?
                .take(f.size + 1)
                .read_to_end(&mut bytes)?;
            validate_file(f, &bytes)?;
            bytes
        } else {
            let bytes = download(client, f, root, |n| progress(done + n))?;
            done += f.size;
            progress(done);
            bytes
        };
        if f.path == "Luffy.Launcher.exe" {
            result.launcher = Some(data);
        } else {
            result.entries.push((PathBuf::from(&f.path), data));
        }
    }
    result
        .entries
        .sort_by_key(|(p, _)| p != Path::new("Luffy.exe"));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    use serde_json::json;

    fn fixture() -> (String, Vec<u8>) {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let encode = |data: &[u8]| data.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let files = ["Luffy.exe", "Luffy.Launcher.exe"].map(|path| {
            json!({
                "path":path, "size":3, "sha256":format!("{:x}", Sha256::digest(b"new")),
                "url":format!("https://example.invalid/{path}")
            })
        });
        let payload = json!({"version":"1.2.3-rc.1","commit":"a".repeat(40),
            "channel":"rc","schemaVersion":1,"files":files})
        .to_string();
        let signature = encode(key.sign(payload.as_bytes()).as_ref());
        (
            encode(key.public_key().as_ref()),
            serde_json::to_vec(&json!({"payload": payload,"signature": signature})).unwrap(),
        )
    }

    #[test]
    fn trusted_manifest_rejects_tampering_wrong_key_and_wrong_channel() {
        let (pin, bytes) = fixture();
        assert!(verify(&bytes, &pin, ReleaseChannel::Rc).is_ok());
        assert!(verify(&bytes, &pin, ReleaseChannel::Stable).is_err());
        assert!(verify(&bytes, &fixture().0, ReleaseChannel::Rc).is_err());
        let changed = String::from_utf8(bytes).unwrap().replace("1.2.3", "1.2.4");
        assert!(verify(changed.as_bytes(), &pin, ReleaseChannel::Rc).is_err());
        assert!(!accepts(ReleaseChannel::Rc, "v1.2.3-dev-rc.1", true));
    }

    #[test]
    fn changed_file_selection_and_noop_update_require_no_network() {
        let (pin, bytes) = fixture();
        let m = verify(&bytes, &pin, ReleaseChannel::Dev).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for f in &m.files {
            assert!(!matches_file(root, f).unwrap());
            fs::write(root.join(&f.path), b"old").unwrap();
            assert!(!matches_file(root, f).unwrap());
            assert!(validate_file(f, b"old").is_err());
            fs::write(root.join(&f.path), b"new").unwrap();
            assert!(matches_file(root, f).unwrap());
        }
        let p = package(
            &http_client(Duration::from_secs(1)).unwrap(),
            &m,
            root,
            |_| panic!("unchanged transfer"),
        )
        .unwrap();
        let launcher = root.join("Luffy.Launcher.exe");
        install::apply(p, root, Some(&launcher), |target| {
            assert_eq!(target, launcher);
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    }

    #[test]
    fn resume_validates_exact_range_or_restarts_from_zero() {
        assert_eq!(resume_offset(200, None, 2, 8).unwrap(), 0);
        assert_eq!(resume_offset(206, Some("bytes 2-7/8"), 2, 8).unwrap(), 2);
        for range in [None, Some("bytes 1-7/8"), Some("bytes 2-7/9")] {
            assert!(resume_offset(206, range, 2, 8).is_err());
        }
    }

    #[test]
    fn candidate_cache_cannot_poison_installed_checksums() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let exe = root.join("Luffy.exe");
        fs::write(&exe, b"old").unwrap();
        fs::write(
            root.join("update-manifest-cache.json"),
            r#"{"version":"999","files":[]}"#,
        )
        .unwrap();
        let sums = root.join("CHECKSUMS.sha256");
        fs::write(&sums, format!("{:x}  Luffy.exe", Sha256::digest(b"new"))).unwrap();
        assert!(!verify_installation(root, &exe).unwrap().healthy);
        fs::write(&sums, "").unwrap();
        assert!(verify_installation(root, &exe).is_err());
    }
}
