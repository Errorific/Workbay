use std::fs;
use std::path::PathBuf;

/// The version `Cargo.toml` releases as, and so the version the changelog must
/// describe.
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn changelog() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("CHANGELOG.md");
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
}

/// The name in a `## [name]` heading, which is `Unreleased` or a version.
fn heading_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("## [")?;
    let (name, _) = rest.split_once(']')?;
    Some(name)
}

/// Whether `date` is written as `YYYY-MM-DD`, the date format Keep a Changelog
/// asks for, with a plausible year, month, and day.
fn is_iso_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }

    let year = date[0..4].parse::<u32>().expect("four digits");
    let month = date[5..7].parse::<u32>().expect("two digits");
    let day = date[8..10].parse::<u32>().expect("two digits");
    year > 0 && (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[test]
fn changelog_gathers_unreleased_changes() {
    let text = changelog();
    assert!(
        text.lines()
            .any(|line| heading_name(line) == Some("Unreleased")),
        "CHANGELOG.md needs a `## [Unreleased]` section to gather changes before a release"
    );
}

#[test]
fn changelog_releases_the_crate_version() {
    let text = changelog();
    let heading = text
        .lines()
        .find(|line| heading_name(line) == Some(VERSION))
        .unwrap_or_else(|| {
            panic!(
                "CHANGELOG.md has no `## [{VERSION}]` section. Release by moving the \
                 `Unreleased` entries into `## [{VERSION}] - YYYY-MM-DD` and bumping \
                 `Cargo.toml` in the same change."
            )
        });

    let date = heading
        .split_once("] - ")
        .map(|(_, date)| date.trim())
        .unwrap_or_default();
    assert!(
        is_iso_date(date),
        "CHANGELOG.md dates the {VERSION} release as {date:?}, but a release date is \
         written as YYYY-MM-DD"
    );
}
