mod legacy;
mod ooxml;

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, String>;
const M: u64 = 1024 * 1024;
const BAD: &str = "The file is damaged or does not match its extension. Save a new copy in Office.";
const LIMIT: &str =
    "File too large. Limits are 64 MiB on disk, 192 MiB unpacked and 32 MiB per XML part.";
const WRITE: &str =
    "Could not write the file. Check permissions and free space, or choose a different folder.";
const VERIFY: &str = "The copy failed verification. Saving was cancelled.";
const LOCK: &str = "The original changed or is locked. Close it in Office and select it again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Docx,
    Xlsx,
    Doc,
    Xls,
}

impl Format {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "docx" => Some(Self::Docx),
            "xlsx" => Some(Self::Xlsx),
            "doc" => Some(Self::Doc),
            "xls" => Some(Self::Xls),
            _ => None,
        }
    }
}

#[derive(Default, Debug, PartialEq, Clone)]
pub struct Report {
    pub counts: [usize; 3],
    pub risks: BTreeSet<&'static str>,
}
impl Report {
    pub fn total(&self) -> usize {
        self.counts.iter().sum()
    }
}
pub struct Job {
    pub path: PathBuf,
    original: Vec<u8>,
    clean: Vec<u8>,
    pub report: Report,
}
fn same(f: &File, data: &[u8]) -> bool {
    let mut b = Vec::new();
    f.take(data.len() as u64 + 1).read_to_end(&mut b).is_ok() && b == data
}
impl Job {
    pub fn load(path: PathBuf) -> Result<Self> {
        let format = Format::from_path(&path).ok_or("Choose a DOCX, DOC, XLSX or XLS file.")?;
        let mut original = Vec::new();
        File::open(&path)
            .and_then(|f| f.take(64 * M + 1).read_to_end(&mut original))
            .map_err(|_| "Could not read the file. Check permissions or close it in Word.")?;
        if original.len() > 64 * M as usize {
            return Err(LIMIT.into());
        }
        let (clean, report) = match format {
            Format::Doc | Format::Xls => legacy::transform(format, &original)?,
            _ if original.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) => {
                return Err(
                    "This file may be encrypted. Save an unencrypted copy in Office.".into(),
                )
            }
            _ => ooxml::transform(format, &original)?,
        };
        Ok(Self {
            path,
            original,
            clean,
            report,
        })
    }
    pub fn save(&self, copy: Option<&Path>) -> Result<PathBuf> {
        let dest = copy.unwrap_or(&self.path);
        if Format::from_path(dest) != Format::from_path(&self.path) {
            return Err("Keep the original file extension when saving a copy.".into());
        }
        if copy.is_some() && dest.try_exists().unwrap_or(true) {
            return Err("That name is taken. Choose a new name for the copy.".into());
        }
        let mut temp = tempfile::Builder::new()
            .prefix(".wisp-")
            .tempfile_in(dest.parent().ok_or(WRITE)?)
            .map_err(|_| WRITE)?;
        temp.write_all(&self.clean)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| WRITE)?;
        if !same(&temp.reopen().map_err(|_| VERIFY)?, &self.clean) {
            return Err(VERIFY.into());
        }
        if copy.is_some() {
            temp.persist_noclobber(dest).map_err(|_| WRITE)?;
        } else {
            // Deny writers during comparison. Windows requires closing the reader before replacement.
            if !fs::symlink_metadata(dest).map_err(|_| LOCK)?.is_file() {
                return Err(LOCK.into());
            }
            let guard = File::options()
                .read(true)
                .share_mode(1 | 4)
                .open(dest)
                .map_err(|_| LOCK)?;
            if !same(&guard, &self.original) {
                return Err(LOCK.into());
            }
            drop(guard);
            temp.persist(dest).map_err(|_| LOCK)?;
        }
        Ok(dest.to_owned())
    }
}
