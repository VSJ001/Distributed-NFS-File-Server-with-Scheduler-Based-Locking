use std::fs::{self, OpenOptions};
use std::path::Path;

use csv::WriterBuilder;

use crate::config::BenchResult;
use crate::metrics::{BenchSummary, ClientSummary};

pub fn append_summary(path: &str, summary: &BenchSummary) -> BenchResult<()> {
    append_record(path, summary)
}

pub fn append_client_summary(path: &str, summary: &ClientSummary) -> BenchResult<()> {
    append_record(path, summary)
}

fn append_record<T: serde::Serialize>(path: &str, record: &T) -> BenchResult<()> {
    ensure_parent_dir(path)?;

    let file_exists = Path::new(path).exists();
    let has_content = file_exists && std::fs::metadata(path)?.len() > 0;

    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;

    let mut writer = WriterBuilder::new()
        .has_headers(!has_content)
        .from_writer(file);

    writer.serialize(record)?;
    writer.flush()?;
    Ok(())
}

fn ensure_parent_dir(path: &str) -> BenchResult<()> {
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}
