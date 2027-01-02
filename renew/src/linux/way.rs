//! The way there.

use std::{io::{self, Read}, time::Duration};

const UNSAFE: &str = "The connection isn’t safe";

fn why(wrong: &ureq::Error) -> String {
    use io::ErrorKind as Kind;
    match wrong {
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => "No internet".into(),
        ureq::Error::Io(e) if matches!(e.kind(), Kind::ConnectionRefused | Kind::HostUnreachable | Kind::NetworkUnreachable | Kind::AddrNotAvailable) => "No internet".into(),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::RequireHttpsOnly(_) => UNSAFE.into(),
        ureq::Error::Io(e) if e.to_string().to_lowercase().contains("certificate") => UNSAFE.into(),
        _ => "The connection broke".into(),
    }
}

/// Reads an address and hands it on piece by piece, up to `most` bytes, until `take` says no. It says nothing but the app's name: no
/// cookies and no version.
pub fn get(name: &str, url: &str, most: u64, take: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, String> {
    let safe = url.starts_with("https://");
    // Only to this computer itself, for trying it.
    if !safe && !(cfg!(any(test, feature = "trial")) && url.starts_with("http://127.0.0.1:")) {
        return Err(UNSAFE.into());
    }
    let seconds = |many| Some(Duration::from_secs(many));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        // GitHub keeps files at another address and sends whoever asks on to it, but never to one that isn't safe.
        .https_only(safe)
        .max_redirects(5)
        .http_status_as_error(false)
        .user_agent(name)
        .accept_encoding("identity")
        .timeout_resolve(seconds(10))
        .timeout_connect(seconds(10))
        .timeout_recv_response(seconds(30))
        // For all of it: a slow line gets there too.
        .timeout_recv_body(seconds(900))
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build().into();
    let mut answer = agent.get(url).call().map_err(|wrong| why(&wrong))?;
    let status = answer.status().as_u16();
    if status != 200 {
        return Ok(status);
    }
    let (mut from, mut part, mut whole) = (answer.body_mut().as_reader(), vec![0_u8; 64 << 10], 0);
    loop {
        let many = from.read(&mut part).map_err(|_| "The connection broke")?;
        if many == 0 {
            return Ok(200);
        }
        whole += many as u64;
        if whole > most {
            return Err("More came than was said".into());
        }
        if !take(&part[..many]) {
            return Ok(200);
        }
    }
}
