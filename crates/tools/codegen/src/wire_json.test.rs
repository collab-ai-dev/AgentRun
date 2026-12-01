use prost_types::field_descriptor_proto::{Label, Type};
use prost_types::{
    DescriptorProto, EnumDescriptorProto, EnumValueDescriptorProto, FieldDescriptorProto,
    FileDescriptorProto, FileDescriptorSet, MessageOptions, OneofDescriptorProto,
};
use serde_json::json;

use super::Schema;

fn field(name: &str, number: i32, ty: Type, label: Label) -> FieldDescriptorProto {
    FieldDescriptorProto {
        name: Some(name.to_string()),
        number: Some(number),
        r#type: Some(ty as i32),
        label: Some(label as i32),
        ..Default::default()
    }
}

fn typed(mut field: FieldDescriptorProto, type_name: &str) -> FieldDescriptorProto {
    field.type_name = Some(type_name.to_string());
    field
}

fn in_oneof(mut field: FieldDescriptorProto, index: i32) -> FieldDescriptorProto {
    field.oneof_index = Some(index);
    field
}

/// `t.Sample` with a field of each kind the reader handles, and `t.Inner`.
fn schema() -> Schema {
    use Label::{Optional as One, Repeated as Many};
    let mut maybe = in_oneof(field("maybe", 7, Type::Uint32, One), 1);
    maybe.proto3_optional = Some(true);
    let labels_entry = DescriptorProto {
        name: Some("LabelsEntry".to_string()),
        field: vec![
            field("key", 1, Type::String, One),
            field("value", 2, Type::String, One),
        ],
        options: Some(MessageOptions {
            map_entry: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    };
    let sample = DescriptorProto {
        name: Some("Sample".to_string()),
        field: vec![
            field("count", 1, Type::Uint64, One),
            field("text", 2, Type::String, One),
            field("blob", 3, Type::Bytes, One),
            typed(field("colors", 4, Type::Enum, Many), ".t.Color"),
            typed(
                field("labels", 5, Type::Message, Many),
                ".t.Sample.LabelsEntry",
            ),
            typed(field("inner", 6, Type::Message, One), ".t.Inner"),
            maybe,
            in_oneof(field("left", 8, Type::String, One), 0),
            in_oneof(typed(field("right", 9, Type::Message, One), ".t.Inner"), 0),
            field("delta", 10, Type::Sint64, One),
            field("bucket", 11, Type::Sfixed64, One),
            field("names", 12, Type::String, Many),
            field("signed", 13, Type::Int32, One),
        ],
        nested_type: vec![labels_entry],
        oneof_decl: vec![
            OneofDescriptorProto {
                name: Some("choice".to_string()),
                options: None,
            },
            OneofDescriptorProto {
                name: Some("_maybe".to_string()),
                options: None,
            },
        ],
        ..Default::default()
    };
    let inner = DescriptorProto {
        name: Some("Inner".to_string()),
        field: vec![
            field("n", 1, Type::Uint32, One),
            field("xs", 2, Type::Uint32, Many),
        ],
        ..Default::default()
    };
    let color = EnumDescriptorProto {
        name: Some("Color".to_string()),
        value: ["COLOR_UNSPECIFIED", "COLOR_RED", "COLOR_BLUE"]
            .iter()
            .zip(0..)
            .map(|(name, number)| EnumValueDescriptorProto {
                name: Some((*name).to_string()),
                number: Some(number),
                options: None,
            })
            .collect(),
        ..Default::default()
    };
    let file = FileDescriptorProto {
        name: Some("t.proto".to_string()),
        package: Some("t".to_string()),
        message_type: vec![sample, inner],
        enum_type: vec![color],
        syntax: Some("proto3".to_string()),
        ..Default::default()
    };
    Schema::new(&FileDescriptorSet { file: vec![file] }).unwrap()
}

fn bytes(text: &str) -> Vec<u8> {
    hex::decode(text).unwrap()
}

#[test]
fn encodes_in_field_order_and_decodes_back() {
    let schema = schema();
    let value = json!({
        "count": 300,
        "text": "hi",
        "blob": "00ff",
        "colors": ["COLOR_RED", "COLOR_BLUE"],
        "labels": {"b": "2", "a": "1"},
        "inner": {"n": 1, "xs": [1, 2]},
        "maybe": 0,
        "right": {},
        "delta": -2,
        "bucket": -1,
        "names": ["x", "y"],
        "signed": -1,
    });
    let encoded = schema.encode("t.Sample", &value).unwrap();
    let expected = concat!(
        "08ac02",                 // count = 300
        "12026869",               // text = "hi"
        "1a0200ff",               // blob
        "22020102",               // colors, packed
        "2a060a0161120131",       // labels["a"] = "1"
        "2a060a0162120132",       // labels["b"] = "2"
        "3206080112020102",       // inner
        "3800",                   // maybe = 0, written: it tracks presence
        "4a00",                   // right = {}
        "5003",                   // delta = -2, zigzag
        "59ffffffffffffffff",     // bucket = -1
        "620178620179",           // names
        "68ffffffffffffffffff01", // signed = -1
    );
    assert_eq!(hex::encode(&encoded), expected);
    assert_eq!(schema.decode("t.Sample", &encoded).unwrap(), value);
}

#[test]
fn leaves_out_proto3_defaults() {
    let schema = schema();
    let value = json!({"count": 0, "text": "", "blob": "", "colors": [], "inner": {}});
    assert_eq!(
        hex::encode(schema.encode("t.Sample", &value).unwrap()),
        "3200"
    );
    assert!(schema.encode("t.Sample", &json!({"unknown": 1})).is_err());
    assert!(
        schema
            .encode("t.Sample", &json!({"colors": ["COLOR_GREEN"]}))
            .is_err()
    );
}

#[test]
fn reads_any_field_order_skips_unknown_fields_and_merges() {
    let schema = schema();
    // text, then count, then an unknown varint (field 99) and an unknown fixed32 (field 98),
    // then inner twice, then left replaced by right.
    let data = bytes(concat!(
        "12026869",
        "0801",
        "98060f",
        "950601000000",
        "32020801",
        "320412020203",
        "420178",
        "4a020802",
    ));
    let decoded = schema.decode("t.Sample", &data).unwrap();
    assert_eq!(
        decoded,
        json!({"text": "hi", "count": 1, "inner": {"n": 1, "xs": [2, 3]}, "right": {"n": 2}})
    );
    // Unpacked repeated numbers are read as well.
    assert_eq!(
        schema.decode("t.Sample", &bytes("20012002")).unwrap(),
        json!({"colors": ["COLOR_RED", "COLOR_BLUE"]})
    );
    // A number the enum does not name stays a number.
    assert_eq!(
        schema.decode("t.Sample", &bytes("2009")).unwrap(),
        json!({"colors": [9]})
    );
}

#[test]
fn refuses_malformed_bytes() {
    let schema = schema();
    for (why, data) in [
        ("a truncated delimited field", "120568"),
        ("a truncated varint", "08ff"),
        ("a varint of 11 bytes", "08ffffffffffffffffffff01"),
        ("a varint over 64 bits", "08ffffffffffffffffff02"),
        ("wire type 2 for a varint", "0a0100"),
        ("wire type 0 for a string", "1001"),
        ("a group", "0b0c"),
        ("field number zero", "0001"),
        ("a string that is not UTF-8", "1201ff"),
        ("a truncated fixed64", "59ffff"),
        ("a truncated nested message", "3203080208"),
    ] {
        assert!(schema.decode("t.Sample", &bytes(data)).is_err(), "{why}");
    }
    assert!(schema.decode("t.Missing", &[]).is_err());
}
