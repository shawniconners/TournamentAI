use super::*;
#[test]
fn three_redirects_revalidate_every_destination_without_authentication() {
    let initial = url("https://example.com/data.csv").unwrap();
    let mut current = initial.clone();
    for hop in 0..3 {
        current = redirected(&current, &format!("/file-{hop}.csv"), hop).unwrap();
    }
    assert!(redirected(&current, "/fourth.csv", 3).is_err());
    for target in [
        "http://example.com/a",
        "https://127.0.0.1/a",
        "https://user:password@example.com/a",
        "https://example.com/a?api_key=secret",
        "https://example.com/a?X-Amz-Signature=secret",
    ] {
        assert!(redirected(&initial, target, 0).is_err());
    }
}
#[test]
fn public_https_only_and_removed_contract_fields_fail_closed() {
    for value in [
        "http://example.com/a.csv",
        "https://user:secret@example.com/a.csv",
        "https://example.com:444/a",
        "https://127.0.0.1/a",
        "https://[::1]/a",
        "https://example.com/a#x",
        "https://example.com/a%2fb",
    ] {
        assert!(url(value).is_err(), "{value}");
    }
    assert!(url("https://example.com/a.csv?year=2025").is_ok());
    for field in [
        "pagination",
        "pointer",
        "pages",
        "credentials",
        "headers",
        "localPath",
        "sourceId",
    ] {
        let mut d = json!({"version":VERSION,"url":"https://example.com/a.csv","format":"csv"});
        d[field] = json!({});
        assert!(serde_json::from_value::<Definition>(d).is_err(), "{field}");
    }
}
#[test]
fn dns_ranges_include_mapped_private_and_special_use_addresses() {
    for ip in [
        "127.0.0.1",
        "10.1.1.1",
        "169.254.169.254",
        "172.16.0.1",
        "192.168.1.1",
        "100.64.1.1",
        "192.0.2.1",
        "198.18.1.1",
        "203.0.113.1",
        "224.0.0.1",
        "::1",
        "fc00::1",
        "fe80::1",
        "2001:db8::1",
        "::ffff:127.0.0.1",
        "2002::1",
    ] {
        assert!(!public(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["8.8.8.8", "2606:4700:4700::1111"] {
        assert!(public(ip.parse().unwrap()));
    }
}
#[test]
fn ranges_and_compression_are_never_whole_file_successes() {
    assert!(complete_response(200, false, None).is_ok());
    assert!(complete_response(200, false, Some(b"identity")).is_ok());
    for code in [206, 204, 400, 401, 403, 404, 500] {
        assert!(complete_response(code, false, None).is_err());
    }
    assert!(complete_response(200, true, None).is_err());
    assert!(complete_response(200, false, Some(b"gzip")).is_err());
}
#[test]
fn streaming_preserves_exact_bytes_unknown_length_hash_and_split_utf8() {
    let input = "date,value\r\n2025-01-01,é\r\n".as_bytes();
    let mut body = Body::new(Vec::new());
    for byte in input {
        body.push(&[*byte]).unwrap();
    }
    let expected = format!("{:x}", Sha256::digest(input));
    let (bytes, count, hash) = body.finish(None, Some(&expected)).unwrap();
    assert_eq!(bytes, input);
    assert_eq!(count, input.len() as u64);
    assert_eq!(hash, expected);
}
#[test]
fn dishonest_length_invalid_encoding_empty_and_hash_mismatch_fail() {
    for length in [2, 4] {
        let mut b = Body::new(Vec::new());
        b.push(b"abc").unwrap();
        assert!(b.finish(Some(length), None).is_err());
    }
    let mut b = Body::new(Vec::new());
    assert!(b.push(&[0xff]).is_err());
    let mut b = Body::new(Vec::new());
    b.push(&[0xc3]).unwrap();
    assert!(b.finish(None, None).is_err());
    assert!(Body::new(Vec::<u8>::new()).finish(None, None).is_err());
    let mut b = Body::new(Vec::new());
    b.push(b"abc").unwrap();
    assert!(b.finish(None, Some(&"0".repeat(64))).is_err());
}
#[test]
fn disk_exhaustion_and_manifest_representation_bound_are_explicit() {
    struct Full;
    impl Write for Full {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("disk full"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert_eq!(
        Body::new(Full).push(b"a"),
        Err("acquisition_staging_storage")
    );
    let mut b = Body::new(Vec::new());
    b.bytes = 200_000 * 4 * 1024 * 1024;
    assert_eq!(b.push(b"a"), Err("raw_manifest_implementation_limit"));
}
