use super::{Format, Report, Result, BAD, LIMIT, M, VERIFY};
use std::{
    collections::HashSet,
    io::{Cursor, Read, Write},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
const PROPS: [&str; 3] = [
    "docprops/core.xml",
    "docprops/app.xml",
    "docprops/custom.xml",
];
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
fn inspect(format: Format, name: &str, bytes: &[u8], r: &mut Report) -> Result<Option<Vec<u8>>> {
    if name.starts_with("_xmlsignatures/")
        || name.ends_with("vbaproject.bin")
        || name.starts_with("xl/macrosheets/")
    {
        return Err(
            "Signed documents and macros are unsupported. Save an unsigned copy without macros."
                .into(),
        );
    }
    let flags = &mut r.risks;
    for (yes, label) in [
        (
            name.starts_with("xl/comments") || name.starts_with("xl/threadedcomments/"),
            "Comments or comment data",
        ),
        (name.starts_with("xl/persons/"), "Contributor data"),
        (name.starts_with("xl/revisions/"), "Tracked changes"),
        (
            name.starts_with("xl/externallinks/") || name == "xl/connections.xml",
            "Workbook connections",
        ),
        (name.starts_with("xl/pivotcache/"), "Pivot cache"),
        (name.starts_with("customxml/"), "Custom XML"),
        (
            name.starts_with("word/embeddings/") || name.starts_with("xl/embeddings/"),
            "Embedded files",
        ),
        (
            name.starts_with("word/media/") || name.starts_with("xl/media/"),
            "Media files",
        ),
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
    let (main_path, content_type) = match format {
        Format::Docx => (
            "word/document.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        ),
        Format::Xlsx => (
            "xl/workbook.xml",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
        ),
        _ => return Err(BAD.into()),
    };
    let main_part = |path: &str| path.trim_start_matches('/') == main_path;
    let valid = match name {
        "[content_types].xml" => {
            tag == "Types"
                && root.children().any(|n| {
                    n.attribute("PartName").is_some_and(main_part)
                        && n.attribute("ContentType") == Some(content_type)
                })
        }
        "_rels/.rels" => {
            tag == "Relationships"
                && root.children().any(|n| {
                    n.attribute("Type")
                        .is_some_and(|t| t.ends_with("/officeDocument"))
                        && n.attribute("Target").is_some_and(main_part)
                        && n.attribute("TargetMode") != Some("External")
                })
        }
        "word/document.xml" => {
            format == Format::Docx
                && tag == "document"
                && ns.contains("wordprocessingml")
                && root.children().any(|n| n.tag_name().name() == "body")
        }
        "xl/workbook.xml" => {
            format == Format::Xlsx
                && tag == "workbook"
                && ns.contains("spreadsheetml")
                && root.descendants().any(|n| n.tag_name().name() == "sheet")
        }
        _ => true,
    };
    if !valid {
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
                return Err("Digitally signed files are unsupported.".into());
            }
        }
        if name.starts_with("xl/") {
            if t == "sheet" && matches!(n.attribute("state"), Some("hidden" | "veryHidden")) {
                flags.insert("Hidden sheets");
            }
            if matches!(t, "row" | "col") && matches!(n.attribute("hidden"), Some("1" | "true")) {
                flags.insert("Hidden rows or columns");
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
pub(super) fn transform(format: Format, input: &[u8]) -> Result<(Vec<u8>, Report)> {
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
        let data = inspect(format, &key, &bytes, &mut report)?.unwrap_or(bytes);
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
    let main = if format == Format::Xlsx {
        "xl/workbook.xml"
    } else {
        "word/document.xml"
    };
    if !["[content_types].xml", "_rels/.rels", main]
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
            if inspect(format, &key, &buf, &mut r)?.as_ref() != Some(&buf) || r.total() != 0 {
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
