use super::*;
#[test]
fn mixed_dns_answers_and_rebound_or_missing_peers_are_rejected() {
    let good = "8.8.8.8:443".parse().unwrap();
    let private = "127.0.0.1:443".parse().unwrap();
    checked_addresses(&[good]).unwrap();
    for answers in [
        vec![],
        vec![good, private],
        vec![good; 129],
        vec!["8.8.8.8:444".parse().unwrap()],
    ] {
        assert_eq!(
            checked_addresses(&answers),
            Err("acquisition_destination_blocked")
        );
    }
    checked_peer(Some(good), &[good]).unwrap();
    for peer in [
        None,
        Some(private),
        Some("8.8.4.4:443".parse().unwrap()),
        Some("8.8.8.8:444".parse().unwrap()),
    ] {
        assert_eq!(
            checked_peer(peer, &[good]),
            Err("acquisition_peer_unverified")
        );
    }
}

// Explicit network gate, run separately from the offline suite. The insecure
// client below is a test-only reachability control; production always verifies TLS.
#[test]
#[ignore = "explicit public-network TLS verification gate"]
fn public_network_tls_peer_and_redirect_boundaries() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let area=std::env::temp_dir().join(format!("TournamentAI-8e-network-{}",std::process::id()));
        std::fs::create_dir_all(&area).unwrap();
        let mut serial=0;
        let mut input=|address:&str| {
            serial+=1;
            let directory=area.join(serial.to_string());std::fs::create_dir(&directory).unwrap();
            Input{definition:Definition{version:VERSION.into(),url:address.into(),format:Format::Csv,title:String::new(),expected_sha256:None},directory}
        };
        let public=input("https://raw.githubusercontent.com/jbrownlee/Datasets/master/daily-total-female-births.csv");
        let manifest=download(&public).await.unwrap();
        let bytes=std::fs::read(public.directory.join("body.bin")).unwrap();
        assert_eq!(manifest["sha256"],format!("{:x}",Sha256::digest(&bytes)));
        assert_eq!(manifest["bytes"],bytes.len());assert_eq!(manifest["complete"],true);
        assert!(manifest["bodyCompletedAtUnixMs"].as_u64().unwrap()>=manifest["retrievalStartedAtUnixMs"].as_u64().unwrap());
        assert_eq!(download(&input("https://localhost/private.csv")).await.unwrap_err(),"acquisition_destination_blocked");
        for address in ["https://self-signed.badssl.com/","https://expired.badssl.com/","https://wrong.host.badssl.com/"] {
            let case=input(address);
            assert_eq!(download(&case).await.unwrap_err(),"acquisition_network_or_tls_failed", "{address}");
            assert!(!case.directory.join("body.bin").exists());
            let control=reqwest::Client::builder().no_proxy().danger_accept_invalid_certs(true).connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(30)).pool_max_idle_per_host(0).build().unwrap();
            let mut reachable=false;
            for _ in 0..3 { if let Ok(response)=control.get(address).send().await {reachable=response.status().is_success();if reachable{break;}}tokio::time::sleep(Duration::from_secs(1)).await; }
            assert!(reachable,"test-only reachability control {address}");
            println!("TLS verification rejected reachable invalid-certificate fixture {address}");
        }
        let three=download(&input("https://httpbingo.org/redirect/3")).await.unwrap();
        assert_eq!(three["redirects"],3);
        assert_eq!(download(&input("https://httpbingo.org/redirect/4")).await.unwrap_err(),"acquisition_redirect_limit");
        // The public fixture server refuses off-site redirects itself. Exercise
        // the production redirect parser and actual private DNS refusal directly.
        let private=redirected(&url("https://httpbingo.org/get").unwrap(),"https://localhost/private.csv",0).unwrap();
        let answers=tokio::net::lookup_host((private.host_str().unwrap(),443)).await.unwrap().collect::<Vec<_>>();
        assert_eq!(checked_addresses(&answers),Err("acquisition_destination_blocked"));
    });
}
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
    let mut seen = std::collections::BTreeSet::new();
    visit(&initial, &mut seen).unwrap();
    visit(&current, &mut seen).unwrap();
    assert_eq!(visit(&initial, &mut seen), Err("acquisition_redirect_loop"));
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
