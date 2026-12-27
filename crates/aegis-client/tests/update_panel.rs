//! The update panel (job 233): no address means no request, the address
//! rules, and a real check and download over TLS on loopback with the test
//! certificate authority and a signed manifest.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use aegis_auth::http::HyperClient;
use aegis_auth::tls::config_with_roots;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Settings;
use aegis_client::update_panel::{AddressError, UpdatePanel, UpdatePhase, address_allowed};
use aegis_client::updates::{DownloadDir, UpdateChecker, UpdateError, UpdateStatus, platform_name};
use aegis_license::{Artifact, Issuer, Manifest, TrustedKeys, Version};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const CA: &[u8] = include_bytes!("fixtures/tls/ca.pem");
const CERT: &[u8] = include_bytes!("fixtures/tls/server.pem");
const KEY: &[u8] = include_bytes!("fixtures/tls/server-pkcs8.pem");

fn sha256_hex(data: &[u8]) -> String {
    use std::fmt::Write;
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// What the server does with every request.
#[derive(Clone)]
struct Reply {
    status: &'static str,
    body: Vec<u8>,
}

/// Starts a TLS server and returns its base address (`https://127.0.0.1:N`).
async fn serve(reply: Reply) -> String {
    let certs: Vec<_> = CertificateDer::pem_slice_iter(CERT)
        .collect::<Result<_, _>>()
        .expect("cert");
    let key = PrivateKeyDer::from_pem_slice(KEY).expect("key");
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .expect("server config");
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("https://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            let reply = reply.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut seen = Vec::new();
                let mut buf = [0u8; 1024];
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    match tls.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => seen.extend_from_slice(&buf[..n]),
                    }
                }
                let head = format!(
                    "HTTP/1.1 {}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    reply.status,
                    reply.body.len()
                );
                let _ = tls.write_all(head.as_bytes()).await;
                let _ = tls.write_all(&reply.body).await;
                let _ = tls.shutdown().await;
            });
        }
    });
    base
}

fn trusting_client() -> HyperClient {
    let mut roots = rustls::RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(CA) {
        roots.add(cert.expect("ca")).expect("root");
    }
    HyperClient::with_tls_config(&config_with_roots(roots).expect("config"))
}

fn temp_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "aegis-update-panel-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn installer(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

/// A manifest for release 9.1.0 on this platform, signed by `issuer`,
/// whose installer is `data` at `url`.
fn manifest(issuer: &Issuer, url: &str, data: &[u8]) -> String {
    let manifest = Manifest {
        version: 1,
        kid: "upd".into(),
        release: "9.1.0".into(),
        published_at: 1_800_000_000,
        artifacts: vec![Artifact {
            platform: platform_name(),
            url: url.to_owned(),
            sha256: sha256_hex(data),
            bytes: data.len() as u64,
        }],
        notes: "Faster.".into(),
    };
    issuer.sign_manifest(&manifest).expect("signs")
}

fn issuer() -> (Issuer, [u8; 32]) {
    let (pkcs8, public) = Issuer::generate().expect("key");
    (Issuer::from_pkcs8(&pkcs8).expect("issuer"), public)
}

fn checker(public: [u8; 32]) -> Arc<UpdateChecker> {
    Arc::new(UpdateChecker::new(
        TrustedKeys::single("upd", public).expect("key"),
        Version::parse("0.1.0").expect("version"),
        platform_name(),
    ))
}

fn has(lines: &[String], text: &str) -> bool {
    lines.iter().any(|l| l.contains(text))
}

fn settings_file(settings: &Settings) -> PathBuf {
    let path = temp_dir().join("settings.json");
    settings.save(&path).expect("saves");
    path
}

#[test]
fn no_address_means_no_request() {
    let en = Catalog::load(Language::En);
    let mut panel = UpdatePanel::new(None, None, None);
    assert_eq!(panel.address(), "");
    assert!(!panel.can_check());
    assert!(panel.start_check().is_none());
    assert_eq!(panel.phase(), &UpdatePhase::Idle);
    assert!(has(&panel.lines(&en), "No update address is set"));

    let (_, public) = issuer();
    let mut panel = UpdatePanel::with_parts("", checker(public), DownloadDir::Folder(temp_dir()));
    assert_eq!(panel.address(), "");
    assert!(!panel.can_check());
    assert!(panel.start_check().is_none());
    assert_eq!(panel.phase(), &UpdatePhase::Idle);
    assert!(has(&panel.lines(&en), "No update address is set"));
}

#[test]
fn the_environment_wins_and_locks_the_address() {
    let path = settings_file(&Settings {
        update_url: "https://a.example/m".into(),
        ..Settings::default()
    });
    let mut panel = UpdatePanel::new(Some(path.clone()), Some("https://b.example/m".into()), None);
    assert_eq!(panel.address(), "https://b.example/m");
    assert!(panel.address_from_env());
    assert_eq!(
        panel.set_address("https://c.example/m"),
        Err(AddressError::FromEnvironment)
    );
    assert_eq!(Settings::load(&path).update_url, "https://a.example/m");
    let en = Catalog::load(Language::En);
    assert!(has(&panel.lines(&en), "comes from AEGIS_UPDATE_URL"));

    let panel = UpdatePanel::new(Some(path), Some(String::new()), None);
    assert_eq!(panel.address(), "https://a.example/m");
    assert!(!panel.address_from_env());
}

#[test]
fn saving_an_address_checks_it_and_keeps_other_settings() {
    let path = settings_file(&Settings {
        standalone_folder: "/x".into(),
        ..Settings::default()
    });
    let mut panel = UpdatePanel::new(Some(path.clone()), None, None);
    for bad in ["http://example.com/m", "ftp://x"] {
        assert!(!address_allowed(bad));
        assert_eq!(panel.set_address(bad), Err(AddressError::NotHttps));
    }
    assert_eq!(panel.address(), "");
    assert!(address_allowed("https://u.example/m"));
    assert_eq!(panel.set_address("  https://u.example/m  "), Ok(()));
    assert_eq!(panel.address(), "https://u.example/m");
    let saved = Settings::load(&path);
    assert_eq!(saved.update_url, "https://u.example/m");
    assert_eq!(saved.standalone_folder, "/x");
    assert!(panel.can_check());

    assert!(address_allowed("http://127.0.0.1:9/m"));
    assert_eq!(panel.set_address("http://127.0.0.1:9/m"), Ok(()));
    assert_eq!(Settings::load(&path).update_url, "http://127.0.0.1:9/m");

    assert!(address_allowed(""));
    assert_eq!(panel.set_address(""), Ok(()));
    assert!(!panel.can_check());
    assert_eq!(Settings::load(&path).update_url, "");
    assert_eq!(Settings::load(&path).standalone_folder, "/x");
}

#[tokio::test(flavor = "multi_thread")]
async fn check_and_download_over_tls() {
    let data = installer(50_000);
    let files_base = serve(Reply {
        status: "200 OK",
        body: data.clone(),
    })
    .await;
    let (issuer, public) = issuer();
    let text = manifest(&issuer, &format!("{files_base}/setup.deb"), &data);
    let manifest_base = serve(Reply {
        status: "200 OK",
        body: text.into_bytes(),
    })
    .await;
    let temp = temp_dir();
    let mut panel = UpdatePanel::with_parts(
        &format!("{manifest_base}/manifest"),
        checker(public),
        DownloadDir::Folder(temp.clone()),
    )
    .with_http(Arc::new(trusting_client()));
    let en = Catalog::load(Language::En);

    let check = panel.start_check().expect("a check starts");
    assert_eq!(panel.phase(), &UpdatePhase::Checking);
    assert!(panel.busy());
    assert!(panel.start_check().is_none());
    assert_eq!(
        panel.set_address("https://x.example/m"),
        Err(AddressError::Busy)
    );
    panel.finish_check(check.await);
    match panel.phase() {
        UpdatePhase::Available(offer) => assert_eq!(offer.release, "9.1.0"),
        other => panic!("expected an offer, got {other:?}"),
    }
    assert!(has(&panel.lines(&en), "9.1.0 is available"));
    assert!(has(&panel.lines(&en), "What is new: Faster."));

    let download = panel.start_download().expect("a download starts");
    assert!(!panel.can_download());
    assert!(matches!(panel.phase(), UpdatePhase::Downloading(_)));
    assert!(panel.start_download().is_none());
    panel.finish_download(download.await);
    let expected = temp.join(format!("AegisTARA-9.1.0-{}.deb", platform_name()));
    assert_eq!(panel.downloaded(), Some(expected.as_path()));
    assert_eq!(std::fs::read(&expected).expect("reads"), data);
    assert_eq!(files(&temp).len(), 1);
    let lines = panel.lines(&en);
    assert!(has(&lines, &expected.display().to_string()));
    assert!(has(&lines, "does not run the installer"));
    assert_eq!(panel.offer().map(|o| o.release.as_str()), Some("9.1.0"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_key_or_wrong_bytes_fail_safely() {
    let data = installer(20_000);
    let files_base = serve(Reply {
        status: "200 OK",
        body: data.clone(),
    })
    .await;
    let url = format!("{files_base}/setup.deb");
    let (issuer_a, public_a) = issuer();
    let (issuer_b, _) = issuer();

    // Signed by a key the checker does not trust.
    let untrusted = serve(Reply {
        status: "200 OK",
        body: manifest(&issuer_b, &url, &data).into_bytes(),
    })
    .await;
    let temp = temp_dir();
    let mut panel = UpdatePanel::with_parts(
        &format!("{untrusted}/manifest"),
        checker(public_a),
        DownloadDir::Folder(temp.clone()),
    )
    .with_http(Arc::new(trusting_client()));
    let check = panel.start_check().expect("a check starts");
    panel.finish_check(check.await);
    assert!(matches!(panel.phase(), UpdatePhase::CheckFailed(_)));
    assert!(!panel.can_download());
    assert!(panel.start_download().is_none());

    // Signed by the trusted key, for other bytes of the same length.
    let mut other = data.clone();
    other[0] ^= 0xff;
    let wrong = serve(Reply {
        status: "200 OK",
        body: manifest(&issuer_a, &url, &other).into_bytes(),
    })
    .await;
    assert_eq!(panel.set_address(&format!("{wrong}/manifest")), Ok(()));
    let check = panel.start_check().expect("a check starts");
    panel.finish_check(check.await);
    assert!(panel.can_download());
    let download = panel.start_download().expect("a download starts");
    panel.finish_download(download.await);
    assert!(matches!(panel.phase(), UpdatePhase::DownloadFailed { .. }));
    assert!(files(&temp).is_empty());
    assert!(panel.can_download());
    assert!(panel.downloaded().is_none());
}

#[test]
fn stale_results_are_ignored() {
    let (issuer, public) = issuer();
    let mut panel = UpdatePanel::with_parts(
        "https://127.0.0.1:9/m",
        checker(public),
        DownloadDir::Folder(temp_dir()),
    );
    panel.finish_check(Ok(UpdateStatus::UpToDate));
    assert_eq!(panel.phase(), &UpdatePhase::Idle);
    panel.finish_download(Ok(PathBuf::from("/tmp/x.deb")));
    assert_eq!(panel.phase(), &UpdatePhase::Idle);

    let status = checker(public)
        .check(&manifest(&issuer, "https://127.0.0.1:9/setup.deb", b"abc"))
        .expect("checks");
    assert!(panel.start_check().is_some());
    panel.finish_check(Ok(status));
    assert!(matches!(panel.phase(), UpdatePhase::Available(_)));
    panel.finish_download(Ok(PathBuf::from("/tmp/x.deb")));
    assert!(matches!(panel.phase(), UpdatePhase::Available(_)));
    panel.finish_check(Ok(UpdateStatus::UpToDate));
    assert!(matches!(panel.phase(), UpdatePhase::Available(_)));
}

#[test]
fn every_phase_is_translated() {
    let (issuer, public) = issuer();
    let checker = checker(public);
    let status = || {
        checker
            .check(&manifest(&issuer, "https://127.0.0.1:9/setup.deb", b"abc"))
            .expect("checks")
    };
    let fresh = || {
        UpdatePanel::with_parts(
            "https://127.0.0.1:9/m",
            Arc::clone(&checker),
            DownloadDir::Folder(temp_dir()),
        )
    };
    let mut panels = Vec::new();
    panels.push(UpdatePanel::with_parts(
        "",
        Arc::clone(&checker),
        DownloadDir::Folder(temp_dir()),
    ));
    panels.push(UpdatePanel::new(
        None,
        Some("https://b.example/m".into()),
        None,
    ));
    panels.push(fresh());
    let mut checking = fresh();
    assert!(checking.start_check().is_some());
    panels.push(checking);
    let results: Vec<Result<UpdateStatus, UpdateError>> = vec![
        Ok(UpdateStatus::UpToDate),
        Ok(UpdateStatus::NoBuildForThisPlatform {
            release: "9.1.0".into(),
        }),
        Ok(status()),
        Err(UpdateError::NotAManifest),
    ];
    for result in results {
        let mut panel = fresh();
        assert!(panel.start_check().is_some());
        panel.finish_check(result);
        panels.push(panel);
    }
    for downloaded in [
        Ok(PathBuf::from("/tmp/x.deb")),
        Err(UpdateError::DownloadMismatch),
    ] {
        let mut panel = fresh();
        assert!(panel.start_check().is_some());
        panel.finish_check(Ok(status()));
        let downloading = {
            let mut p = fresh();
            assert!(p.start_check().is_some());
            p.finish_check(Ok(status()));
            assert!(p.start_download().is_some());
            p
        };
        panels.push(downloading);
        assert!(panel.start_download().is_some());
        panel.finish_download(downloaded);
        panels.push(panel);
    }
    let kinds: Vec<_> = panels
        .iter()
        .map(|p| std::mem::discriminant(p.phase()))
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect();
    assert_eq!(kinds.len(), 9, "every phase is covered");
    let errors = [
        AddressError::FromEnvironment,
        AddressError::NotHttps,
        AddressError::Busy,
        AddressError::Save("disk full".into()),
    ];
    for language in Language::all() {
        let catalog = Catalog::load(language);
        for panel in &panels {
            for line in panel.lines(&catalog) {
                assert!(!line.contains("[app-settings"), "{language:?}: {line}");
            }
        }
        for error in &errors {
            let text = error.message(&catalog);
            assert!(!text.contains("[app-settings"), "{language:?}: {text}");
        }
    }
}
