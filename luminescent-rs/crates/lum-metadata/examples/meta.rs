//! For `tools/check_metadata_python.py`:
//!
//!     cargo run -p lum-metadata --example meta -- table <files>              the tables as JSON
//!     cargo run -p lum-metadata --example meta -- strip <out> <q> <paths>    clean copies, like --strip-metadata

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("table") => {
            let tables: serde_json::Map<String, serde_json::Value> = args[1..]
                .iter()
                .map(|p| {
                    let table = lum_metadata::table(&PathBuf::from(p));
                    (p.clone(), serde_json::to_value(table).unwrap_or_default())
                })
                .collect();
            println!("{}", serde_json::Value::Object(tables));
            ExitCode::SUCCESS
        }
        Some("strip") if args.len() >= 4 => {
            let out = PathBuf::from(&args[1]);
            let quality = args[2].parse().unwrap_or(95);
            let paths: Vec<PathBuf> = args[3..].iter().map(PathBuf::from).collect();
            let options = lum_metadata::Options { jpeg_quality: quality, ..Default::default() };
            let (done, errors) = lum_metadata::strip_paths(&paths, &out, &options);
            println!("{}", lum_metadata::summary(done, &errors, &out));
            if errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        _ => {
            eprintln!("meta table <files> | meta strip <out> <quality> <paths>");
            ExitCode::from(2)
        }
    }
}
