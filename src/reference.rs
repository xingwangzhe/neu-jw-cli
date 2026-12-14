use clap::Args;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    error::Error,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub(super) type RefreshResults = Vec<(String, Result<()>)>;
const SEED_DATE: &str = "2026-12-14";
const LIMIT: u64 = 8 * 1024 * 1024;
static SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Args, Clone, Copy, Default)]
pub(super) struct Flags {
    /// Refresh from NEU, validate the full result, then replace the local JSON cache.
    #[arg(long, alias = "live-only", conflicts_with = "offline")]
    pub refresh: bool,
    /// Read only the local JSON or shipped seed. Never query NEU.
    #[arg(long)]
    pub offline: bool,
}

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    version: u8,
    updated: String,
    origin: String,
    data: T,
}

#[derive(Serialize)]
pub(super) struct Metadata {
    pub source: &'static str,
    pub updated: String,
    pub origin: String,
}

pub(super) fn root() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("NEU_JW_CACHE_DIR") {
        let path = PathBuf::from(path);
        return if path.is_absolute() {
            Ok(path)
        } else {
            Err("NEU_JW_CACHE_DIR must be absolute".into())
        };
    }
    Ok(dirs::config_dir()
        .ok_or("No user configuration directory")?
        .join("neu-jw")
        .join("reference"))
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::File::open(path) {
        Ok(file) => {
            if !file.metadata()?.is_file() {
                return Err("Reference cache must be a regular file".into());
            }
            let mut bytes = Vec::new();
            file.take(LIMIT + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > LIMIT {
                return Err("Reference JSON exceeds 8 MiB".into());
            }
            Ok(Some(serde_json::from_slice(&bytes)?))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn write<T: Serialize>(path: &Path, data: &T, replace: bool) -> Result<()> {
    let dir = path.parent().ok_or("Missing cache directory")?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".neu-jw-{}-{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let saved = (|| -> Result<()> {
        serde_json::to_writer(&mut file, data)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        if replace {
            fs::rename(&tmp, path)?;
        } else {
            match fs::hard_link(&tmp, path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
            fs::remove_file(&tmp)?;
        }
        Ok(())
    })();
    if saved.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    saved
}

pub(super) fn get<T: DeserializeOwned + Serialize>(
    key: &str,
    flags: Flags,
    origin: &str,
    valid: impl Fn(&T) -> bool,
    fetch: impl FnOnce() -> Result<T>,
) -> Result<(T, Metadata)> {
    if key.is_empty()
        || !key
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Err("Invalid reference cache key".into());
    }
    let file = format!("{key}.json");
    let path = root()?.join(&file);
    if !flags.refresh {
        if let Ok(Some(saved)) = read::<Envelope<T>>(&path) {
            if saved.version == 1 && saved.origin == origin && valid(&saved.data) {
                return Ok((
                    saved.data,
                    Metadata {
                        source: "cache",
                        updated: saved.updated,
                        origin: saved.origin,
                    },
                ));
            }
        }
        if let Some(seed) = super::paths::reference_seed(&file)? {
            if let Some(data) = read::<T>(&seed)? {
                if valid(&data) {
                    let entry = Envelope {
                        version: 1,
                        updated: SEED_DATE.into(),
                        origin: origin.to_owned(),
                        data,
                    };
                    // A stale/invalid existing file is never overwritten by a seed.
                    if !path.exists() {
                        write(&path, &entry, false)?;
                    }
                    return Ok((
                        entry.data,
                        Metadata {
                            source: "bundled-snapshot",
                            updated: entry.updated,
                            origin: entry.origin,
                        },
                    ));
                }
            }
        }
        if flags.offline {
            return Err(
                format!("No usable local {key} data; run with --refresh while online").into(),
            );
        }
    }
    let data = fetch()?;
    if !valid(&data) {
        return Err(
            format!("NEU returned invalid or out-of-range {key} data; cache unchanged").into(),
        );
    }
    let entry = Envelope {
        version: 1,
        updated: super::calendar::beijing_date(SystemTime::now())?.to_string(),
        origin: origin.to_owned(),
        data,
    };
    write(&path, &entry, true)?;
    Ok((
        entry.data,
        Metadata {
            source: "live",
            updated: entry.updated,
            origin: entry.origin,
        },
    ))
}

pub(super) fn refresh_all(mut out: impl Write) -> Result<()> {
    use super::{bell_times, calendar, calendar_image, free_rooms, room};
    let mut results = vec![
        ("bell-times".to_owned(), bell_times::refresh()),
        ("annual-calendar".to_owned(), calendar_image::refresh()),
        ("rooms".to_owned(), room::refresh_directory()),
    ];
    results.extend(calendar::refresh_terms());
    results.extend(free_rooms::refresh_all());
    let mut failures = 0;
    for (name, result) in results {
        match result {
            Ok(()) => writeln!(out, "{name}: refreshed")?,
            Err(e) => {
                failures += 1;
                writeln!(out, "{name}: unchanged ({e})")?;
            }
        }
    }
    if failures > 0 {
        return Err(format!("{failures} reference datasets could not be refreshed").into());
    }
    Ok(())
}

const SEEDS: [(&str, &str); 9] = [
    ("bell-times", "NEU homepage"),
    ("annual-calendar", "https://www.neu.edu.cn/xl.htm"),
    ("current-term", "NEU current teaching calendar"),
    ("term-2026-2027-1", "NEU teaching weeks"),
    ("rooms", "NEU classroom directory"),
    ("campuses", "NEU room filter dictionary"),
    ("buildings", "NEU room filter dictionary"),
    ("room-types", "NEU room filter dictionary"),
    ("periods", "NEU room filter dictionary"),
];

pub(super) fn init(mut out: impl Write) -> Result<()> {
    let root = root()?;
    let mut count = 0;
    for (key, origin) in SEEDS {
        let leaf = format!("{key}.json");
        let path = root.join(&leaf);
        if path.exists() {
            continue;
        }
        if let Some(seed) = super::paths::reference_seed(&leaf)? {
            let data: serde_json::Value = read(&seed)?.ok_or("Missing shipped seed")?;
            write(
                &path,
                &Envelope {
                    version: 1,
                    updated: SEED_DATE.into(),
                    origin: origin.into(),
                    data,
                },
                false,
            )?;
            count += 1;
        }
    }
    writeln!(out, "Initialized {count} missing reference JSON files")?;
    Ok(())
}
