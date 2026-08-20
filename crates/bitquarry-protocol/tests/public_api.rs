#![forbid(unsafe_code)]

use bitquarry_protocol::bencode;
use bitquarry_protocol::{Magnet, Metainfo, MetainfoKind};

#[test]
fn public_magnet_api_accepts_a_v1_btih() {
    let magnet: Magnet = "magnet:?xt=urn:btih:0000000000000000000000000000000000000000&dn=empty"
        .parse()
        .unwrap();
    assert_eq!(magnet.info_hash, [0; 20]);
    assert_eq!(magnet.display_name.as_deref(), Some("empty"));
}

#[test]
fn public_bencode_api_exposes_the_exact_info_slice() {
    let input = b"d4:infod4:name1:xee";
    let document = bencode::decode(input).unwrap();
    assert_eq!(document.top_level_info_bytes(), Some(&b"d4:name1:xe"[..]));
}

#[test]
fn public_metainfo_api_normalizes_a_zero_length_v1_file() {
    let input = b"d4:infod6:lengthi0e4:name5:empty12:piece lengthi16384e6:pieces0:ee";
    let metainfo = Metainfo::from_bytes(input).unwrap();
    assert_eq!(metainfo.kind, MetainfoKind::V1);
    assert_eq!(metainfo.total_length, 0);
    assert_eq!(metainfo.files[0].path, ["empty"]);
    assert!(metainfo.piece_hashes.is_empty());
}
