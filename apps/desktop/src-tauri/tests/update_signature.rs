use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};

const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDMwRTY0RjMzMzY5Qzk4RjMKUldUem1KdzJNMC9tTUpSRzQxbnU2YzVSemNkRVhFbk9rMEM1cTZuM1ZyNWFBM3RJV1BKVjZaa3QK";
const PAYLOAD: &[u8] = include_bytes!("fixtures/update-payload.txt");
const DETACHED_SIGNATURE: &str = include_str!("fixtures/update-payload.txt.sig");

fn verifier() -> (PublicKey, Signature) {
    let public_key = STANDARD.decode(PUBLIC_KEY).expect("base64 public key");
    let public_key = std::str::from_utf8(&public_key).expect("UTF-8 public key");
    let signature = STANDARD
        .decode(DETACHED_SIGNATURE.trim())
        .expect("base64 signature");
    let signature = std::str::from_utf8(&signature).expect("UTF-8 signature");
    (
        PublicKey::decode(public_key).expect("minisign public key"),
        Signature::decode(signature).expect("minisign signature"),
    )
}

#[test]
fn production_public_key_accepts_the_signed_fixture() {
    let (public_key, signature) = verifier();
    public_key
        .verify(PAYLOAD, &signature, true)
        .expect("fixture signature should verify");
}

#[test]
fn production_public_key_rejects_a_tampered_fixture() {
    let (public_key, signature) = verifier();
    let mut tampered = PAYLOAD.to_vec();
    tampered[0] ^= 1;
    assert!(public_key.verify(&tampered, &signature, true).is_err());
}

#[test]
fn generated_feed_shape_is_accepted_by_the_tauri_updater() {
    let feed = serde_json::json!({
        "version": "0.4.1",
        "notes": "Local signed update fixture.",
        "pub_date": "2026-08-21T10:08:36.0138102Z",
        "url": "http://127.0.0.1:18420/BitQuarry-v0.4.0-windows-x64-setup.exe",
        "signature": DETACHED_SIGNATURE.trim(),
        "size": 2_664_857_u64,
    });
    serde_json::from_value::<tauri_plugin_updater::RemoteRelease>(feed)
        .expect("generated feed must match Tauri's dynamic updater schema");
}
