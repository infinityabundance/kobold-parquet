# kobold-parquet

The COBOL fixed-record -> Apache Parquet **schema + encoding-plan** mapper. Given a declared COBOL
record layout, it produces the Parquet `message` schema (a physical type plus a logical/converted type
per column) and a per-column encoding/compression plan recommendation. It **emits** the schema as text
and a serializable plan; it does **not** link the `parquet` crate or write `.parquet` files.

**Part of KOBOLD** -- a forensic archaeology and evidence system for legacy COBOL estates.
Independently-authored tooling; contains no GnuCOBOL source. Standalone: depends only on
`serde`/`serde_json`.

## Mapping rules
| COBOL encoding | Parquet physical | Parquet logical |
|---|---|---|
| `Alphanumeric{len}` (`PIC X(n)`) | `binary` | `STRING` |
| `DisplayNumeric`/`Packed`, scale > 0 | `int32` (<=9 digits), `int64` (<=18), else `fixed_len_byte_array` | `DECIMAL(digits, scale)` |
| `DisplayNumeric`/`Packed`, scale = 0 | `int32`/`int64` by digit count (decimal byte array above 18) | `INT(bits, signed)` |
| `Binary{bytes,signed}` (`COMP`) | `int32` (<=4 bytes) / `int64` | `INT(bits, signed)` |
| `Float` (`COMP-1`) | `float` | -- |
| `Double` (`COMP-2`) | `double` | -- |

Encoding/compression recommendations: low-cardinality strings get `RLE_DICTIONARY`/`SNAPPY`; decimals
get `PLAIN`/`ZSTD`; numerics and floats get `PLAIN`/`SNAPPY`.

## CLI
```
kobold-parquet map <layout.json> [--schema | --json] [--pretty]
```
`--schema` (default) prints the Parquet `message` schema text; `--json` prints the full per-column
plan as JSON. Layout JSON:
```json
{"name":"CUSTOMER","fields":[
  {"name":"cust_name","encoding":{"alphanumeric":{"len":20}}},
  {"name":"balance","encoding":{"packed":{"digits":9,"scale":2,"signed":true}}}]}
```

## License
Apache-2.0 (see LICENSE).

## Future work
Writing actual `.parquet` output files (by linking the `parquet` crate) is a documented future
feature; today this crate emits the schema and encoding plan only.
