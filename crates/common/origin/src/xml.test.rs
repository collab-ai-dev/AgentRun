use super::*;

const LIST_PARTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListPartsResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
  <Bucket>b</Bucket><Key>objects/sha256:ab.cd</Key><UploadId>u&amp;1</UploadId>
  <PartNumberMarker>0</PartNumberMarker>
  <IsTruncated>false</IsTruncated>
  <Part><PartNumber>1</PartNumber><ETag>&quot;e1&quot;</ETag><Size>5242880</Size></Part>
  <Part>
    <PartNumber>2</PartNumber>
    <ETag>"e2"</ETag>
    <Size>10</Size>
  </Part>
</ListPartsResult>"#;

#[test]
fn elements_are_found_by_name_in_order() {
    let parts: Vec<_> = elements(LIST_PARTS, "Part").collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(text(parts[0], "PartNumber").unwrap(), "1");
    assert_eq!(text(parts[0], "ETag").unwrap(), "\"e1\"");
    assert_eq!(text(parts[1], "ETag").unwrap(), "\"e2\"");
    assert_eq!(text(parts[1], "Size").unwrap(), "10");
    assert_eq!(text(LIST_PARTS, "UploadId").unwrap(), "u&1");
    assert_eq!(text(LIST_PARTS, "IsTruncated").unwrap(), "false");
}

#[test]
fn a_name_that_only_starts_like_the_tag_is_not_it() {
    // `<PartNumberMarker>` is not `<PartNumber>`, and `<Parts>` is not `<Part>`.
    let xml = "<PartNumberMarker>7</PartNumberMarker><Parts>x</Parts><PartNumber>3</PartNumber>";
    assert_eq!(text(xml, "PartNumber").unwrap(), "3");
    assert_eq!(elements(xml, "Part").count(), 0);
}

#[test]
fn attributes_and_empty_elements_are_read() {
    let xml = r#"<Root a="1"><Code x="y">NoSuchKey</Code><Empty/><Empty /></Root>"#;
    assert_eq!(text(xml, "Code").unwrap(), "NoSuchKey");
    assert_eq!(elements(xml, "Empty").collect::<Vec<_>>(), vec!["", ""]);
    assert!(text(xml, "Absent").is_none());
}

#[test]
fn an_unclosed_element_is_not_read() {
    assert!(text("<Code>NoSuch", "Code").is_none());
    assert!(text("<Code", "Code").is_none());
}

#[test]
fn entities_unescape_and_escape_round_trips() {
    assert_eq!(
        unescape("a&lt;b&gt;&amp;&quot;&apos;&#65;&#x42;"),
        "a<b>&\"'AB"
    );
    assert_eq!(
        unescape("fish & chips &unknown; &"),
        "fish & chips &unknown; &"
    );
    let raw = "\"etag\" <&> 'x'";
    assert_eq!(unescape(&escape(raw)), raw);
    assert!(matches!(escape("plain"), Cow::Borrowed(_)));
}
