use super::*;

const ID: &str =
    "dv1-ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6-0190f1e2d3c47a5b8c6d7e8f90a1b2c3";

fn record() -> VersionRecord {
    VersionRecord {
        id: DiskVersionId::parse(ID).unwrap(),
        sequence: 12,
        cuts: BTreeMap::from([(
            Disk::Data,
            CutRecord {
                head: "c12.d1.cow".to_owned(),
                size_bytes: 4_294_967_296,
            },
        )]),
        source: VersionSource::Call,
        taken_at_ms: 1_766_900_000_000,
        labels: BTreeMap::from([("step".to_owned(), "12".to_owned())]),
        keep: false,
        durability: Durability::LOCAL,
        expires_at_ms: None,
        upload_refused: None,
        amendments: 0,
    }
}

#[test]
fn a_record_has_these_bytes() {
    let text = format!(
        r#"{{"id":"{ID}","sequence":12,"cuts":{{"data":{{"head":"c12.d1.cow","size_bytes":4294967296}}}},"source":"call","taken_at_ms":1766900000000,"labels":{{"step":"12"}},"keep":false,"durability":{{"state":"local"}}}}"#
    );
    assert_eq!(String::from_utf8(record().encode().unwrap()).unwrap(), text);
    assert_eq!(
        VersionRecord::decode("f", text.as_bytes()).unwrap(),
        record()
    );
}

#[test]
fn a_durable_record_names_its_document_and_its_layers() {
    let durable = VersionRecord {
        cuts: BTreeMap::from([
            (
                Disk::Data,
                CutRecord {
                    head: "d".to_owned(),
                    size_bytes: 8192,
                },
            ),
            (
                Disk::Root,
                CutRecord {
                    head: "r".to_owned(),
                    size_bytes: 4096,
                },
            ),
        ]),
        source: VersionSource::Schedule,
        keep: true,
        durability: Durability::Durable {
            chain: DurableChain {
                document: "sha256:aa".to_owned(),
                layers: vec![DurableLayer {
                    level: 0,
                    blocks: Some("sha256:bb".to_owned()),
                }],
            },
        },
        expires_at_ms: Some(1_767_504_800_000),
        upload_refused: Some(UploadRefused::OverQuota),
        ..record()
    };
    let text = String::from_utf8(durable.encode().unwrap()).unwrap();
    assert!(
        text.contains(r#""cuts":{"root":{"head":"r","size_bytes":4096},"data":{"#),
        "{text}"
    );
    assert!(text.contains(r#""source":"schedule""#), "{text}");
    assert!(
        text.ends_with(
            r#""durability":{"state":"durable","chain":{"document":"sha256:aa","layers":[{"level":0,"blocks":"sha256:bb"}]}},"expires_at_ms":1767504800000,"upload_refused":"over_quota"}"#
        ),
        "{text}"
    );
    assert_eq!(
        VersionRecord::decode("f", text.as_bytes()).unwrap(),
        durable
    );
    let uploading = VersionRecord {
        durability: Durability::UPLOADING,
        ..record()
    };
    assert!(uploading.uploading() && !durable.uploading());
}

#[test]
fn a_field_that_nobody_knows_is_refused() {
    let text = String::from_utf8(record().encode().unwrap()).unwrap();
    let later = text.replacen(r#""keep":false"#, r#""keep":false,"later":1"#, 1);
    let in_cut = text.replacen(r#""size_bytes":4294967296"#, r#""size_bytes":1,"x":2"#, 1);
    let in_state = text.replacen(r#""state":"local""#, r#""state":"local","x":2"#, 1);
    for bad in [&later, &in_cut, &in_state, &text[..text.len() - 1]] {
        assert_ne!(bad, &text);
        let error =
            VersionRecord::decode("00000000000000000012.version", bad.as_bytes()).unwrap_err();
        assert!(
            error.to_string().contains("00000000000000000012.version"),
            "{error}"
        );
    }
}

fn vectors(name: &str) -> Vec<serde_json::Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/disk-versions")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn every_record_of_the_vectors_is_read_and_written_back_byte_for_byte() {
    for item in vectors("record.valid.json") {
        let (name, text) = (&item["name"], item["encoding"].as_str().unwrap());
        let record = VersionRecord::decode("f", text.as_bytes()).unwrap();
        let written = String::from_utf8(record.encode().unwrap()).unwrap();
        assert_eq!(written, text, "{name}");
        assert_eq!(
            serde_json::to_value(&record).unwrap(),
            item["record"],
            "{name}"
        );
    }
}

#[test]
fn every_bad_record_of_the_vectors_is_refused() {
    for item in vectors("record.invalid.json") {
        let (name, text) = (&item["name"], item["encoding"].as_str().unwrap());
        assert!(
            VersionRecord::decode("f", text.as_bytes()).is_err(),
            "{name}"
        );
    }
}
