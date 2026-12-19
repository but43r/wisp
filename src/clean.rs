use std::{
    collections::{BTreeSet, HashSet},
    fs::{self, File},
    io::{Cursor, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

pub type Result<T> = std::result::Result<T, String>;
const M: u64 = 1024 * 1024;
const BAD: &str = "Damaged or unsupported file. Save a new DOCX in Word and try again.";
const LIMIT: &str =
    "Limit exceeded. Use a DOCX under 64 MiB, 192 MiB unpacked and 32 MiB per XML part.";
const WRITE: &str =
    "Could not write the file. Check permissions and free space, or choose a different folder.";
const VERIFY: &str = "The copy failed verification. Saving was cancelled.";
const LOCK: &str = "The original changed or is locked. Close Word and select the file again.";
const PROPS: [&str; 3] = [
    "docprops/core.xml",
    "docprops/app.xml",
    "docprops/custom.xml",
];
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
fn xml(data: &[u8]) -> Result<roxmltree::Document<'_>> {
    if data.len() > 32 * M as usize {
        return Err(LIMIT.into());
    }
    roxmltree::Document::parse_with_options(
        std::str::from_utf8(data).map_err(|_| BAD)?,
        roxmltree::ParsingOptions {
            nodes_limit: 800_000,
            ..Default::default()
        },
    )
    .map_err(|_| BAD.into())
}
fn inspect(name: &str, bytes: &[u8], r: &mut Report) -> Result<Option<Vec<u8>>> {
    if name.starts_with("_xmlsignatures/") || name.ends_with("vbaproject.bin") {
        return Err(
            "Signed documents and macros are unsupported. Save an unsigned DOCX without macros first.".into(),
        );
    }
    let flags = &mut r.risks;
    for (yes, label) in [
        (name.starts_with("customxml/"), "Custom XML"),
        (name.starts_with("word/embeddings/"), "Embedded files"),
        (name.starts_with("word/media/"), "Media files"),
        (name.starts_with("docprops/thumbnail"), "Document thumbnail"),
        (
            name.starts_with("word/people") || name.starts_with("word/persons"),
            "Contributor data",
        ),
        (
            name.starts_with("word/comments"),
            "Comments or comment data",
        ),
        (
            name.starts_with("docprops/")
                && !PROPS.contains(&name)
                && !name.ends_with('/')
                && !name.contains("thumbnail"),
            "Other docProps parts",
        ),
    ] {
        if yes {
            flags.insert(label);
        }
    }
    if !name.ends_with(".xml") && !name.ends_with(".rels") {
        return Ok(None);
    }
    let doc = xml(bytes)?;
    let root = doc.root_element();
    let tag = root.tag_name().name();
    let ns = root.tag_name().namespace().unwrap_or_default();
    if let Some(i) = PROPS.iter().position(|p| *p == name) {
        let expect = [
            "core-properties",
            "extended-properties",
            "custom-properties",
        ][i];
        if !ns.ends_with(expect)
            || tag
                != if i == 0 {
                    "coreProperties"
                } else {
                    "Properties"
                }
            || ns.contains(['"', '<', '&'])
        {
            return Err(BAD.into());
        }
        r.counts[i] = root.children().filter(|n| n.is_element()).count();
        return Ok(Some(
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><{tag} xmlns="{ns}"/>"#
            )
            .into_bytes(),
        ));
    }
    const MAIN: &str =
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
    if name == "[content_types].xml"
        && (tag != "Types"
            || !root.children().any(|n| {
                n.attribute("PartName") == Some("/word/document.xml")
                    && n.attribute("ContentType") == Some(MAIN)
            }))
    {
        return Err(BAD.into());
    }
    if name == "_rels/.rels"
        && (tag != "Relationships"
            || !root.children().any(|n| {
                n.attribute("Type")
                    .is_some_and(|t| t.ends_with("/officeDocument"))
                    && matches!(
                        n.attribute("Target"),
                        Some("word/document.xml" | "/word/document.xml")
                    )
            }))
    {
        return Err(BAD.into());
    }
    if name == "word/document.xml"
        && (tag != "document"
            || !ns.contains("wordprocessingml")
            || !root.children().any(|n| n.tag_name().name() == "body"))
    {
        return Err(BAD.into());
    }
    if tag == "coreProperties" || tag == "Properties" && ns.ends_with("-properties") {
        flags.insert("Nonstandard properties");
    }
    for n in doc.descendants().filter(|n| n.is_element()) {
        let t = n.tag_name().name();
        if t == "Relationship" {
            if n.attribute("TargetMode") == Some("External") {
                flags.insert("External links");
            }
            if n.attribute("Type")
                .is_some_and(|s| s.contains("/digital-signature/"))
            {
                return Err("Digitally signed DOCX files are unsupported.".into());
            }
        }
        if !name.starts_with("word/") {
            continue;
        }
        match t {
            "comment" | "commentRangeStart" | "commentReference" => {
                flags.insert("Comments or comment data");
            }
            "ins" | "del" | "delText" | "moveFrom" | "moveTo" | "cellIns" | "cellDel"
            | "cellMerge" | "conflictIns" | "conflictDel" => {
                flags.insert("Tracked changes");
            }
            "vanish" | "webHidden" => {
                flags.insert("Hidden text markers");
            }
            "docVar" => {
                flags.insert("Document variables");
            }
            "mailMerge" => {
                flags.insert("Mail merge data");
            }
            "fldSimple" | "instrText" => {
                flags.insert("Word fields");
            }
            _ if t.ends_with("Change")
                || t.starts_with("moveFromRange")
                || t.starts_with("moveToRange") =>
            {
                flags.insert("Tracked changes");
            }
            _ => {}
        }
        if n.attributes()
            .any(|a| matches!(a.name(), "author" | "initials" | "userId"))
        {
            flags.insert("Contributor names or IDs");
        }
    }
    Ok(None)
}
// No extraction to disk. Compare every rebuilt part with the expected payload.
fn transform(input: &[u8]) -> Result<(Vec<u8>, Report)> {
    let mut src = ZipArchive::new(Cursor::new(input)).map_err(|_| BAD)?;
    // ZipArchive indexes by name. Reject ambiguous or ZIP64 directories
    // instead of silently accepting a duplicate entry hidden by that index.
    let end = input
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or(BAD)?;
    let count = input.get(end + 10..end + 12).ok_or(BAD)?;
    if u16::from_le_bytes([count[0], count[1]]) as usize != src.len() {
        return Err(BAD.into());
    }
    if src.len() > 4096 {
        return Err(LIMIT.into());
    }
    let mut dst = ZipWriter::new(Cursor::new(Vec::new()));
    let mut report = Report::default();
    let mut names = HashSet::new();
    let mut remaining = 192 * M;
    for i in 0..src.len() {
        let mut f = src.by_index(i).map_err(|_| BAD)?;
        let name = f.name().to_owned();
        let key = name.to_ascii_lowercase();
        if f.enclosed_name().is_none()
            || name.contains(['\\', ':', '\0', '�'])
            || name.split('/').any(|x| x == ".." || x == ".")
            || !names.insert(key.clone())
            || f.is_symlink()
        {
            return Err(BAD.into());
        }
        remaining = remaining.checked_sub(f.size()).ok_or(LIMIT)?;
        let size = f.size();
        let mut bytes = vec![];
        (&mut f)
            .take(size + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| BAD)?;
        if bytes.len() as u64 != size {
            return Err(BAD.into());
        }
        let data = inspect(&key, &bytes, &mut report)?.unwrap_or(bytes);
        let opt = SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
        if f.is_dir() {
            if size != 0 {
                return Err(BAD.into());
            }
            dst.add_directory(name, opt).map_err(|_| BAD)?;
        } else {
            dst.start_file(name, opt).map_err(|_| BAD)?;
            dst.write_all(&data).map_err(|_| BAD)?;
        }
    }
    if !["[content_types].xml", "_rels/.rels", "word/document.xml"]
        .iter()
        .all(|n| names.contains(*n))
    {
        return Err(BAD.into());
    }
    let bytes = dst.finish().map_err(|_| BAD)?.into_inner();
    let mut check = ZipArchive::new(Cursor::new(&bytes)).map_err(|_| VERIFY)?;
    if check.len() != src.len() {
        return Err(VERIFY.into());
    }
    for i in 0..check.len() {
        let mut a = src.by_index(i).map_err(|_| VERIFY)?;
        let mut b = check.by_index(i).map_err(|_| VERIFY)?;
        if a.name() != b.name() {
            return Err(VERIFY.into());
        }
        let mut buf = Vec::new();
        b.read_to_end(&mut buf).map_err(|_| VERIFY)?;
        let key = b.name().to_ascii_lowercase();
        if PROPS.contains(&key.as_str()) {
            let mut r = Report::default();
            if inspect(&key, &buf, &mut r)?.as_ref() != Some(&buf) || r.total() != 0 {
                return Err(VERIFY.into());
            }
        } else {
            let mut raw = Vec::new();
            a.read_to_end(&mut raw).map_err(|_| VERIFY)?;
            if raw != buf {
                return Err(VERIFY.into());
            }
        }
    }
    Ok((bytes, report))
}
fn is_docx(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
}
fn same(f: &File, data: &[u8]) -> bool {
    let mut b = Vec::new();
    f.take(data.len() as u64 + 1).read_to_end(&mut b).is_ok() && b == data
}
impl Job {
    pub fn load(path: PathBuf) -> Result<Self> {
        if !is_docx(&path) {
            return Err("Wisp needs a DOCX. For older DOC files, open Word and choose Save As → Word Document (*.docx).".into());
        }
        let mut original = Vec::new();
        File::open(&path)
            .and_then(|f| f.take(64 * M + 1).read_to_end(&mut original))
            .map_err(|_| "Could not read the file. Check permissions or close it in Word.")?;
        if original.len() > 64 * M as usize {
            return Err(LIMIT.into());
        }
        if original.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
            return Err(
                "Legacy format or password protection. Save an unencrypted DOCX in Word first."
                    .into(),
            );
        }
        let (clean, report) = transform(&original)?;
        Ok(Self {
            path,
            original,
            clean,
            report,
        })
    }
    pub fn save(&self, copy: Option<&Path>) -> Result<PathBuf> {
        let dest = copy.unwrap_or(&self.path);
        if !is_docx(dest) {
            return Err("Use a file name ending in .docx.".into());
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
