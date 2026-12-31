use super::Compression;

#[test]
fn each_compression_has_one_spelling() {
    let levels = (1..=22).map(|level| (format!("zstd:{level}"), Compression::Zstd(level)));
    let named = [
        ("lz4".to_owned(), Compression::Lz4),
        ("none".to_owned(), Compression::None),
    ];
    for (text, compression) in named.into_iter().chain(levels) {
        assert_eq!(Compression::parse(&text).unwrap(), compression, "{text}");
        assert_eq!(compression.to_string(), text);
    }
    for text in [
        "", "zstd", "zstd:", "zstd:0", "zstd:23", "zstd:01", "zstd:+3", "zstd:3 ", " zstd:3",
        "zstd:-1", "zstd:256", "ZSTD:3", "LZ4", "lz4:9", "None", "gzip",
    ] {
        let error = Compression::parse(text).unwrap_err().to_string();
        assert!(error.contains(&format!("`{text}` is none of")), "{error}");
    }
}
