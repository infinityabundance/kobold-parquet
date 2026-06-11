//! # kobold-parquet
//!
//! The COBOL fixed-record -> Apache Parquet **schema + encoding-plan** mapper. Given a declared
//! COBOL record layout, it produces (a) the Parquet `message` schema -- a Parquet physical type plus
//! a logical/converted type for every column -- and (b) a per-column encoding and compression plan
//! recommendation. It **emits** the schema as text and a serializable plan; it does *not* link the
//! `parquet` crate or write `.parquet` files. Writing actual `.parquet` output via the `parquet`
//! crate is a documented future feature.
//!
//! Part of the KOBOLD ecosystem -- independently-authored forensic tooling, Apache-2.0. This crate
//! contains **no GnuCOBOL/libcob source** and depends only on `serde`/`serde_json`. The byte formats
//! it projects (packed-decimal, display-numeric, binary, fixed records) are public, long-documented
//! data conventions, and the Parquet type system it targets is the public Parquet specification.
//!
//! ## Mapping rules
//! The mapping from a [`CobolEncoding`] to a Parquet [`PhysicalType`] + [`LogicalType`] is faithful to
//! the Parquet logical-type spec:
//!
//! * `Alphanumeric{len}` (`PIC X(n)`) -> [`PhysicalType::ByteArray`] + [`LogicalType::String`].
//! * `DisplayNumeric`/`Packed` with `scale > 0` -> the smallest physical type that holds `digits`
//!   decimal digits ([`PhysicalType::Int32`] if `digits <= 9`, [`PhysicalType::Int64`] if
//!   `digits <= 18`, else a [`PhysicalType::FixedLenByteArray`]) carrying
//!   [`LogicalType::Decimal`]`{ precision: digits, scale }`.
//! * `DisplayNumeric`/`Packed` with `scale == 0` (integers) -> [`PhysicalType::Int32`] /
//!   [`PhysicalType::Int64`] by digit count, carrying [`LogicalType::Int`]. (At >18 digits a decimal
//!   FixedLenByteArray is still used, because no native integer is wide enough.)
//! * `Binary{bytes,signed}` (`COMP`/`COMP-5`) -> a native integer sized to the byte width, with an
//!   [`LogicalType::Int`] annotation.
//! * `Float` (`COMP-1`) -> [`PhysicalType::Float`]; `Double` (`COMP-2`) -> [`PhysicalType::Double`].
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

/// How a COBOL field is physically encoded on the fixed record. Mirrors the usual `USAGE` clauses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum CobolEncoding {
    /// `PIC X(len)` -- opaque alphanumeric text of `len` bytes.
    Alphanumeric { len: u32 },
    /// `PIC 9(d)V9(s) [DISPLAY]` -- zoned/display numeric; `digits` total, `scale` fractional.
    DisplayNumeric { digits: u32, scale: u32, signed: bool },
    /// `PIC S9(d)V9(s) COMP-3` -- packed (BCD) decimal; `digits` total, `scale` fractional.
    Packed { digits: u32, scale: u32, signed: bool },
    /// `COMP`/`COMP-4`/`COMP-5` -- binary integer of `bytes` width.
    Binary { bytes: u32, signed: bool },
    /// `COMP-1` -- single-precision IEEE 754.
    Float,
    /// `COMP-2` -- double-precision IEEE 754.
    Double,
}

/// A field within the COBOL record: a name plus its physical encoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CobolField {
    pub name: String,
    pub encoding: CobolEncoding,
}

/// A declared COBOL record layout: a name and its ordered fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CobolLayout {
    pub name: String,
    #[serde(default)]
    pub fields: Vec<CobolField>,
}

/// A Parquet *physical* type -- the on-disk primitive. `FixedLenByteArray` carries its fixed width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum PhysicalType {
    Boolean,
    Int32,
    Int64,
    Float,
    Double,
    ByteArray,
    FixedLenByteArray { len: u32 },
}

impl PhysicalType {
    /// The Parquet primitive keyword used inside a `message` schema.
    pub fn keyword(&self) -> String {
        match self {
            PhysicalType::Boolean => "boolean".to_string(),
            PhysicalType::Int32 => "int32".to_string(),
            PhysicalType::Int64 => "int64".to_string(),
            PhysicalType::Float => "float".to_string(),
            PhysicalType::Double => "double".to_string(),
            PhysicalType::ByteArray => "binary".to_string(),
            PhysicalType::FixedLenByteArray { len } => format!("fixed_len_byte_array({len})"),
        }
    }
}

/// A Parquet *logical* (converted) type -- how the physical bytes should be interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum LogicalType {
    /// No logical annotation -- the physical type stands alone (e.g. raw `float`/`double`).
    None,
    /// UTF-8 / opaque string annotation on a `binary` column.
    String,
    /// `DECIMAL(precision, scale)`.
    Decimal { precision: u32, scale: u32 },
    /// `INT(bits, signed)` integer annotation.
    Int { bits: u32, signed: bool },
}

impl LogicalType {
    /// The `(...)` annotation as it appears in a `message` schema, or `None` when unannotated.
    pub fn annotation(&self) -> Option<String> {
        match self {
            LogicalType::None => None,
            LogicalType::String => Some("STRING".to_string()),
            LogicalType::Decimal { precision, scale } => Some(format!("DECIMAL({precision},{scale})")),
            LogicalType::Int { bits, signed } => {
                Some(format!("INT({bits},{})", if *signed { "true" } else { "false" }))
            }
        }
    }
}

/// One fully-mapped Parquet column: physical + logical type and an encoding/compression plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParquetColumn {
    pub name: String,
    pub physical: PhysicalType,
    pub logical: LogicalType,
    /// Recommended column encoding, e.g. `"RLE_DICTIONARY"` or `"PLAIN"`.
    pub encoding: String,
    /// Recommended column compression codec, e.g. `"SNAPPY"` or `"ZSTD"`.
    pub compression: String,
}

/// The mapped Parquet schema for a whole layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParquetSchema {
    pub name: String,
    pub columns: Vec<ParquetColumn>,
}

/// The smallest physical type that holds `digits` decimal digits as a Parquet DECIMAL backing store.
///
/// Parquet allows `DECIMAL` on `int32` (<=9 digits), `int64` (<=18 digits) or `fixed_len_byte_array`
/// (any precision; width = ceil(bits/8) where bits is enough for 10^precision).
fn decimal_backing(digits: u32) -> PhysicalType {
    if digits <= 9 {
        PhysicalType::Int32
    } else if digits <= 18 {
        PhysicalType::Int64
    } else {
        // A signed 2's-complement field wide enough for `digits` decimal digits. Each decimal digit
        // needs log2(10) bits; add one bit for the sign, then round up to whole bytes.
        let bits = (digits as f64 * std::f64::consts::LOG2_10).ceil() as u32 + 1;
        let len = bits.div_ceil(8);
        PhysicalType::FixedLenByteArray { len }
    }
}

/// The native integer physical type for an integer of `digits` decimal digits, or `None` if no
/// native Parquet integer is wide enough (i.e. `digits > 18`).
fn integer_backing(digits: u32) -> Option<PhysicalType> {
    if digits <= 9 {
        Some(PhysicalType::Int32)
    } else if digits <= 18 {
        Some(PhysicalType::Int64)
    } else {
        None
    }
}

/// Number of `INT(bits, _)` to annotate a native integer physical type with.
fn int_bits(physical: &PhysicalType) -> u32 {
    match physical {
        PhysicalType::Int32 => 32,
        PhysicalType::Int64 => 64,
        _ => 64,
    }
}

/// Recommend `(encoding, compression)` for a column given its physical/logical type.
///
/// Heuristics: strings are typically low-to-moderate cardinality in legacy records (codes, names,
/// flags) and dictionary-encode well; numerics and decimals are better served by `PLAIN` plus a
/// general-purpose codec, since dictionary encoding rarely helps high-cardinality numeric columns.
fn recommend_plan(physical: &PhysicalType, logical: &LogicalType) -> (String, String) {
    match (physical, logical) {
        (_, LogicalType::String) => ("RLE_DICTIONARY".to_string(), "SNAPPY".to_string()),
        (_, LogicalType::Decimal { .. }) => ("PLAIN".to_string(), "ZSTD".to_string()),
        (PhysicalType::Float | PhysicalType::Double, _) => ("PLAIN".to_string(), "SNAPPY".to_string()),
        (_, LogicalType::Int { .. }) => ("PLAIN".to_string(), "SNAPPY".to_string()),
        _ => ("PLAIN".to_string(), "SNAPPY".to_string()),
    }
}

/// Map a single COBOL field to its Parquet column, applying the documented mapping rules.
pub fn map_field(field: &CobolField) -> ParquetColumn {
    let (physical, logical) = match field.encoding {
        CobolEncoding::Alphanumeric { .. } => (PhysicalType::ByteArray, LogicalType::String),
        CobolEncoding::DisplayNumeric { digits, scale, .. }
        | CobolEncoding::Packed { digits, scale, .. } => {
            if scale > 0 {
                let physical = decimal_backing(digits);
                (physical, LogicalType::Decimal { precision: digits, scale })
            } else if let Some(physical) = integer_backing(digits) {
                let bits = int_bits(&physical);
                (physical, LogicalType::Int { bits, signed: signedness(&field.encoding) })
            } else {
                // Too wide for a native integer: fall back to a DECIMAL(digits, 0) byte array.
                let physical = decimal_backing(digits);
                (physical, LogicalType::Decimal { precision: digits, scale: 0 })
            }
        }
        CobolEncoding::Binary { bytes, signed } => {
            let physical = if bytes <= 4 { PhysicalType::Int32 } else { PhysicalType::Int64 };
            let bits = int_bits(&physical);
            (physical, LogicalType::Int { bits, signed })
        }
        CobolEncoding::Float => (PhysicalType::Float, LogicalType::None),
        CobolEncoding::Double => (PhysicalType::Double, LogicalType::None),
    };
    let (encoding, compression) = recommend_plan(&physical, &logical);
    ParquetColumn { name: field.name.clone(), physical, logical, encoding, compression }
}

/// The signedness of a numeric encoding (alphanumeric/float/double are treated as signed=true for
/// the purposes of an INT annotation we never actually emit on them).
fn signedness(encoding: &CobolEncoding) -> bool {
    match encoding {
        CobolEncoding::DisplayNumeric { signed, .. }
        | CobolEncoding::Packed { signed, .. }
        | CobolEncoding::Binary { signed, .. } => *signed,
        _ => true,
    }
}

/// Map a whole COBOL layout to a Parquet schema.
pub fn map_layout(layout: &CobolLayout) -> ParquetSchema {
    ParquetSchema {
        name: layout.name.clone(),
        columns: layout.fields.iter().map(map_field).collect(),
    }
}

/// Render the classic Parquet `message` schema text for a [`ParquetSchema`].
///
/// Every column is emitted as `required`, since a fixed COBOL record has no notion of a NULL field.
pub fn to_message_schema(schema: &ParquetSchema) -> String {
    let mut out = String::new();
    out.push_str(&format!("message {} {{\n", schema.name));
    for col in &schema.columns {
        let kw = col.physical.keyword();
        match col.logical.annotation() {
            Some(ann) => out.push_str(&format!("  required {} {} ({});\n", kw, col.name, ann)),
            None => out.push_str(&format!("  required {} {};\n", kw, col.name)),
        }
    }
    out.push_str("}\n");
    out
}

/// Serialize a [`ParquetSchema`] (the full encoding/compression plan) to JSON.
pub fn to_json(schema: &ParquetSchema, pretty: bool) -> Result<String, serde_json::Error> {
    if pretty {
        serde_json::to_string_pretty(schema)
    } else {
        serde_json::to_string(schema)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(field: CobolField) -> ParquetColumn {
        map_field(&field)
    }

    #[test]
    fn alphanumeric_maps_to_string_byte_array() {
        let c = col(CobolField {
            name: "customer".into(),
            encoding: CobolEncoding::Alphanumeric { len: 20 },
        });
        assert_eq!(c.physical, PhysicalType::ByteArray);
        assert_eq!(c.logical, LogicalType::String);
        assert_eq!(c.encoding, "RLE_DICTIONARY");
    }

    #[test]
    fn packed_decimal_s9_7_v99_maps_to_decimal() {
        // PIC S9(7)V99 COMP-3 -> 9 total digits, scale 2 -> int32 DECIMAL(9,2)
        let c = col(CobolField {
            name: "amount".into(),
            encoding: CobolEncoding::Packed { digits: 9, scale: 2, signed: true },
        });
        assert_eq!(c.physical, PhysicalType::Int32);
        assert_eq!(c.logical, LogicalType::Decimal { precision: 9, scale: 2 });
    }

    #[test]
    fn wide_packed_decimal_uses_int64() {
        // 12 digits, scale 2 -> int64 DECIMAL(12,2)
        let c = col(CobolField {
            name: "big".into(),
            encoding: CobolEncoding::Packed { digits: 12, scale: 2, signed: true },
        });
        assert_eq!(c.physical, PhysicalType::Int64);
        assert_eq!(c.logical, LogicalType::Decimal { precision: 12, scale: 2 });
    }

    #[test]
    fn very_wide_decimal_uses_fixed_len_byte_array() {
        let c = col(CobolField {
            name: "huge".into(),
            encoding: CobolEncoding::Packed { digits: 25, scale: 4, signed: true },
        });
        match c.physical {
            PhysicalType::FixedLenByteArray { len } => assert!(len >= 11, "len={len}"),
            other => panic!("expected fixed_len_byte_array, got {other:?}"),
        }
        assert_eq!(c.logical, LogicalType::Decimal { precision: 25, scale: 4 });
    }

    #[test]
    fn integer_display_numeric_maps_to_int32() {
        // PIC 9(4) -> int32 INT(32,false)
        let c = col(CobolField {
            name: "count".into(),
            encoding: CobolEncoding::DisplayNumeric { digits: 4, scale: 0, signed: false },
        });
        assert_eq!(c.physical, PhysicalType::Int32);
        assert_eq!(c.logical, LogicalType::Int { bits: 32, signed: false });
    }

    #[test]
    fn large_integer_maps_to_int64() {
        let c = col(CobolField {
            name: "id".into(),
            encoding: CobolEncoding::DisplayNumeric { digits: 12, scale: 0, signed: true },
        });
        assert_eq!(c.physical, PhysicalType::Int64);
        assert_eq!(c.logical, LogicalType::Int { bits: 64, signed: true });
    }

    #[test]
    fn very_wide_integer_falls_back_to_decimal() {
        let c = col(CobolField {
            name: "wide".into(),
            encoding: CobolEncoding::DisplayNumeric { digits: 20, scale: 0, signed: true },
        });
        match c.physical {
            PhysicalType::FixedLenByteArray { .. } => {}
            other => panic!("expected fixed_len_byte_array, got {other:?}"),
        }
        assert_eq!(c.logical, LogicalType::Decimal { precision: 20, scale: 0 });
    }

    #[test]
    fn binary_maps_by_width() {
        let small = col(CobolField {
            name: "b4".into(),
            encoding: CobolEncoding::Binary { bytes: 4, signed: true },
        });
        assert_eq!(small.physical, PhysicalType::Int32);
        let big = col(CobolField {
            name: "b8".into(),
            encoding: CobolEncoding::Binary { bytes: 8, signed: true },
        });
        assert_eq!(big.physical, PhysicalType::Int64);
    }

    #[test]
    fn float_and_double() {
        let f = col(CobolField { name: "f".into(), encoding: CobolEncoding::Float });
        assert_eq!(f.physical, PhysicalType::Float);
        assert_eq!(f.logical, LogicalType::None);
        let d = col(CobolField { name: "d".into(), encoding: CobolEncoding::Double });
        assert_eq!(d.physical, PhysicalType::Double);
        assert_eq!(d.logical, LogicalType::None);
    }

    #[test]
    fn decimal_gets_plain_zstd_plan() {
        let c = col(CobolField {
            name: "amount".into(),
            encoding: CobolEncoding::Packed { digits: 9, scale: 2, signed: true },
        });
        assert_eq!(c.encoding, "PLAIN");
        assert_eq!(c.compression, "ZSTD");
    }

    #[test]
    fn message_schema_renders_expected_lines() {
        let layout = CobolLayout {
            name: "CUSTOMER".into(),
            fields: vec![
                CobolField { name: "cust_name".into(), encoding: CobolEncoding::Alphanumeric { len: 20 } },
                CobolField { name: "balance".into(), encoding: CobolEncoding::Packed { digits: 9, scale: 2, signed: true } },
                CobolField { name: "count".into(), encoding: CobolEncoding::DisplayNumeric { digits: 4, scale: 0, signed: false } },
                CobolField { name: "rate".into(), encoding: CobolEncoding::Double },
            ],
        };
        let schema = map_layout(&layout);
        let text = to_message_schema(&schema);
        assert!(text.starts_with("message CUSTOMER {\n"), "{text}");
        assert!(text.contains("required binary cust_name (STRING);"), "{text}");
        assert!(text.contains("required int32 balance (DECIMAL(9,2));"), "{text}");
        assert!(text.contains("required int32 count (INT(32,false));"), "{text}");
        assert!(text.contains("required double rate;"), "{text}");
        assert!(text.trim_end().ends_with('}'), "{text}");
    }

    #[test]
    fn json_roundtrips() {
        let layout = CobolLayout {
            name: "REC".into(),
            fields: vec![CobolField {
                name: "x".into(),
                encoding: CobolEncoding::Alphanumeric { len: 3 },
            }],
        };
        let schema = map_layout(&layout);
        let json = to_json(&schema, false).unwrap();
        let back: ParquetSchema = serde_json::from_str(&json).unwrap();
        assert_eq!(schema, back);
    }

    #[test]
    fn layout_json_deserializes() {
        let src = r#"{"name":"R","fields":[
            {"name":"x","encoding":{"alphanumeric":{"len":10}}},
            {"name":"amt","encoding":{"packed":{"digits":7,"scale":2,"signed":true}}}]}"#;
        let layout: CobolLayout = serde_json::from_str(src).unwrap();
        assert_eq!(layout.fields.len(), 2);
        let schema = map_layout(&layout);
        assert_eq!(schema.columns[1].logical, LogicalType::Decimal { precision: 7, scale: 2 });
        assert_eq!(schema.columns[1].physical, PhysicalType::Int32);
    }
}
