//! A private self-signed trust root and a P-256 leaf for one listener IP.
//! The root signing key is only held during issuance. The persisted private
//! signing key belongs to the listener leaf, which cannot issue certificates.

use std::{
    io::{Read, Write},
    net::Ipv4Addr,
    path::Path,
    sync::Arc,
};

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{Duration, Utc};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING},
};
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};

pub(super) struct Identity {
    pub tls: Arc<ServerConfig>,
    pub fingerprint: String,
    pub trust_fingerprint: String,
    pub pem: String,
}

struct Bundle {
    leaf: Vec<u8>,
    root: Vec<u8>,
    leaf_key: Vec<u8>,
}

impl Bundle {
    fn read(mut data: &[u8]) -> Result<Self, String> {
        fn take(data: &mut &[u8]) -> Option<Vec<u8>> {
            let length = u16::from_be_bytes(data.get(..2)?.try_into().ok()?) as usize;
            let part = data.get(2..2 + length)?.to_vec();
            *data = data.get(2 + length..)?;
            Some(part)
        }
        let leaf = take(&mut data).ok_or("Invalid TLS certificate.")?;
        let root = take(&mut data).ok_or("Invalid TLS trust certificate.")?;
        let leaf_key = take(&mut data).ok_or("Invalid TLS private key.")?;
        if !data.is_empty() {
            return Err("Invalid TLS identity file.".into());
        }
        Ok(Self { leaf, root, leaf_key })
    }

    fn save(&self, directory: &Path, path: &Path) -> Result<(), String> {
        let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(display)?;
        hud_platform_win::acl::private_file(temp.path(), false).map_err(display)?;
        for part in [&self.leaf, &self.root, &self.leaf_key] {
            temp.write_all(&(part.len() as u16).to_be_bytes())
                .map_err(display)?;
            temp.write_all(part).map_err(display)?;
        }
        temp.as_file().sync_all().map_err(display)?;
        temp.persist_noclobber(path).map_err(display)?;
        Ok(())
    }
}

pub(super) fn load(data: &Path, ip: Ipv4Addr) -> Result<Identity, String> {
    let anchor = data.canonicalize().map_err(display)?;
    let directory = crate::workspace::memory::checked_path(&anchor, &anchor.join("remote-tls"))?;
    hud_platform_win::acl::private_directory(&directory)?;
    let path = crate::workspace::memory::checked_path(&anchor, &directory.join(format!("{ip}.identity")))?;
    let bundle = match std::fs::File::open(&path) {
        Ok(file) => {
            let mut data = Vec::new();
            file.take(16384).read_to_end(&mut data).map_err(display)?;
            Bundle::read(&data)?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let bundle = generate(ip)?;
            bundle.save(&directory, &path)?;
            bundle
        }
        Err(error) => return Err(display(error)),
    };
    let fingerprint = format!("{:x}", Sha256::digest(&bundle.leaf));
    let trust_fingerprint = format!("{:x}", Sha256::digest(&bundle.root));
    let encoded = STANDARD.encode(&bundle.root);
    let body = encoded
        .as_bytes()
        .chunks(64)
        .map(|chunk| String::from_utf8_lossy(chunk))
        .collect::<Vec<_>>()
        .join("\n");
    let tls = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(display)?
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(bundle.leaf)],
            PrivatePkcs8KeyDer::from(bundle.leaf_key).into(),
        )
        .map_err(display)?;
    Ok(Identity {
        tls: Arc::new(tls),
        fingerprint,
        trust_fingerprint,
        pem: format!("-----BEGIN CERTIFICATE-----\n{body}\n-----END CERTIFICATE-----\n"),
    })
}

fn display(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn generate(ip: Ipv4Addr) -> Result<Bundle, String> {
    let rng = SystemRandom::new();
    let (authority, _) = signing_key(&rng)?;
    let (listener, leaf_key) = signing_key(&rng)?;
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let issuer = name(&format!("Agent HUD trust root {}", &suffix[..12]));
    let subject = name(&format!("Agent HUD Gateway {ip}"));
    let constraints = seq(&[
        oid(&[0x55, 0x1d, 0x13]),
        der(1, &[0xff]),
        der(4, &seq(&[der(1, &[0xff]), der(2, &[0])])),
    ]);
    let root = certificate(
        &rng,
        &authority,
        &authority,
        &issuer,
        &issuer,
        vec![constraints, usage(1, 0x06)],
    )?;
    let san = seq(&[oid(&[0x55, 0x1d, 0x11]), der(4, &seq(&[der(0x87, &ip.octets())]))]);
    let eku = seq(&[
        oid(&[0x55, 0x1d, 0x25]),
        der(4, &seq(&[oid(&[0x2b, 6, 1, 5, 5, 7, 3, 1])])),
    ]);
    let leaf = certificate(
        &rng,
        &authority,
        &listener,
        &issuer,
        &subject,
        vec![san, eku, usage(7, 0x80)],
    )?;
    Ok(Bundle { root, leaf, leaf_key })
}

fn signing_key(rng: &SystemRandom) -> Result<(EcdsaKeyPair, Vec<u8>), String> {
    let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, rng)
        .map_err(|_| "Could not generate a gateway signing key.")?;
    let signing = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, key.as_ref(), rng)
        .map_err(|_| "Could not read the gateway signing key.")?;
    Ok((signing, key.as_ref().to_vec()))
}

fn name(value: &str) -> Vec<u8> {
    seq(&[der(
        0x31,
        &seq(&[oid(&[0x55, 4, 3]), der(0x0c, value.as_bytes())]),
    )])
}

fn usage(unused: u8, flags: u8) -> Vec<u8> {
    seq(&[
        oid(&[0x55, 0x1d, 0x0f]),
        der(1, &[0xff]),
        der(4, &der(3, &[unused, flags])),
    ])
}

fn certificate(
    rng: &SystemRandom,
    signer: &EcdsaKeyPair,
    public: &EcdsaKeyPair,
    issuer: &[u8],
    subject: &[u8],
    extensions: Vec<Vec<u8>>,
) -> Result<Vec<u8>, String> {
    let mut serial = [0u8; 16];
    rng.fill(&mut serial)
        .map_err(|_| "Could not allocate a certificate serial.")?;
    serial[0] = (serial[0] & 0x7f) | 1;
    let algorithm = seq(&[oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02])]);
    let now = Utc::now();
    let time = |value: chrono::DateTime<Utc>| der(0x18, value.format("%Y%m%d%H%M%SZ").to_string().as_bytes());
    let validity = seq(&[time(now - Duration::days(1)), time(now + Duration::days(365))]);
    let public_key = seq(&[
        seq(&[
            oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01]),
            oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07]),
        ]),
        bit_string(public.public_key().as_ref()),
    ]);
    let tbs = seq(&[
        der(0xa0, &der(2, &[2])),
        der(2, &serial),
        algorithm.clone(),
        issuer.to_vec(),
        validity,
        subject.to_vec(),
        public_key,
        der(0xa3, &seq(&extensions)),
    ]);
    let signature = signer
        .sign(rng, &tbs)
        .map_err(|_| "Could not sign the gateway certificate.")?;
    Ok(seq(&[tbs, algorithm, bit_string(signature.as_ref())]))
}

fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    der(0x30, &parts.concat())
}
fn oid(bytes: &[u8]) -> Vec<u8> {
    der(6, bytes)
}
fn bit_string(bytes: &[u8]) -> Vec<u8> {
    der(3, &[&[0], bytes].concat())
}

fn der(tag: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if bytes.len() < 128 {
        out.push(bytes.len() as u8);
    } else {
        let length = bytes.len().to_be_bytes();
        let first = length
            .iter()
            .position(|value| *value != 0)
            .unwrap_or(length.len() - 1);
        out.push(0x80 | (length.len() - first) as u8);
        out.extend_from_slice(&length[first..]);
    }
    out.extend_from_slice(bytes);
    out
}
