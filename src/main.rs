//! `kobold-parquet` CLI: map a declared COBOL record layout (JSON) to an Apache Parquet schema and
//! encoding plan. By default it prints the classic Parquet `message` schema text; `--json` prints the
//! full per-column plan (physical/logical type + encoding/compression recommendation) as JSON.
//!
//! Usage:
//!   kobold-parquet map <layout.json> [--schema | --json] [--pretty]
//!
//! The layout JSON matches [`kobold_parquet::CobolLayout`], e.g.:
//!   {"name":"CUSTOMER","fields":[
//!      {"name":"cust_name","encoding":{"alphanumeric":{"len":20}}},
//!      {"name":"balance","encoding":{"packed":{"digits":9,"scale":2,"signed":true}}}]}
#![forbid(unsafe_code)]

use kobold_parquet::{map_layout, to_json, to_message_schema, CobolLayout};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 || args[1] != "map" {
        eprintln!("usage: kobold-parquet map <layout.json> [--schema | --json] [--pretty]");
        return ExitCode::from(2);
    }

    let layout_path = &args[2];
    let mut as_json = false;
    let mut pretty = false;
    for a in &args[3..] {
        match a.as_str() {
            "--schema" => as_json = false,
            "--json" => as_json = true,
            "--pretty" => pretty = true,
            other => {
                eprintln!("error: unknown argument {other}");
                return ExitCode::from(2);
            }
        }
    }

    let src = match std::fs::read_to_string(layout_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read layout {layout_path}: {e}");
            return ExitCode::from(2);
        }
    };
    let layout: CobolLayout = match serde_json::from_str(&src) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: invalid layout JSON: {e}");
            return ExitCode::from(2);
        }
    };

    let schema = map_layout(&layout);
    if as_json {
        match to_json(&schema, pretty) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("error: serialize plan: {e}");
                return ExitCode::from(2);
            }
        }
    } else {
        print!("{}", to_message_schema(&schema));
    }
    ExitCode::SUCCESS
}
