use super::*;
use tempfile::TempDir;

use super::lifecycle::{
    close_at, close_from_status, create_generated_with, create_with, generated_petnames,
    generated_slug, is_generated_word, require_usable_generated_words,
};
use super::listing::list_summary;
use std::fs;
use std::io;

use petname::Petnames;

use crate::agent;

fn slug(value: &str) -> Slug {
    Slug::parse(value).expect("valid slug")
}

fn manifest() -> Manifest {
    Manifest::new("2026-11-16T05:12:34Z".parse().expect("timestamp"))
}

fn archived_manifest() -> Manifest {
    let mut manifest = manifest();
    manifest.archived_at = Some("2026-11-20T01:02:03Z".parse().expect("timestamp"));
    manifest
}

/// Creates a directory holding a manifest, so that it is a bay.
fn write_bay(path: &Path) {
    fs::create_dir_all(path).expect("creates the bay directory");
    manifest::write(path, &manifest()).expect("writes the manifest");
}

/// Creates an archived bay in `root` under `name`.
fn write_archived(root: &Path, name: &str) -> PathBuf {
    let path = root.join(ARCHIVE_DIRECTORY).join(name);
    fs::create_dir_all(&path).expect("creates the archive entry");
    manifest::write(&path, &archived_manifest()).expect("writes the manifest");
    path
}

fn archive_name(value: &str) -> ArchiveName {
    ArchiveName::parse(value).expect("valid archive name")
}

mod archive;
mod creation;
mod fields;
mod listing;
mod prune;
