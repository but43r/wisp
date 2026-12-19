//! Office 97-2003 compound files. Rebuilding the container also drops unused
//! sectors that can still hold old property values after in-place deletion.
use super::{Format, Report, Result, BAD, LIMIT, M, VERIFY};
use cfb::CompoundFile;
use std::{
    io::{Cursor, Read, Write},
    path::Path,
};

const SUMMARY: &str = "\u{5}SummaryInformation";
const DETAILS: &str = "\u{5}DocumentSummaryInformation";
const PROTECTED: &str = "Encrypted, signed or macro-enabled files are not supported.";
const VERSION: &str = "Use a Word or Excel 97-2003 file, or save as DOCX or XLSX.";

fn dword(data: &[u8], start: usize) -> Result<usize> {
    let bytes = data.get(start..start + 4).ok_or(BAD)?;
    Ok(u32::from_le_bytes(bytes.try_into().map_err(|_| BAD)?) as usize)
}

// MS-OLEPS: the second section in DocumentSummaryInformation holds custom
// properties. Dictionary and code page entries describe the stream itself.
fn count_properties(data: &[u8], group: usize, r: &mut Report) -> Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    if !data.starts_with(&[0xfe, 0xff]) {
        return Err(BAD.into());
    }
    let sections = dword(data, 24)?;
    if sections == 0 || sections > 1 + group {
        return Err(BAD.into());
    }
    for section in 0..sections {
        let offset = dword(data, 44 + section * 20)?;
        let len = dword(data, offset)?;
        let table = data.get(offset..offset + len).ok_or(BAD)?;
        let entries = dword(table, 4)?;
        if entries > len.saturating_sub(8) / 8 {
            return Err(BAD.into());
        }
        for index in 0..entries {
            let id = dword(table, 8 + index * 8)?;
            if group == 1 && section == 0 && id == 0x18 {
                return Err(PROTECTED.into());
            }
            if (2..0x8000_0000).contains(&id) {
                r.counts[group + section] += 1
            }
        }
    }
    Ok(())
}

fn inspect_doc(data: &[u8], r: &mut Report) -> Result<&'static str> {
    if data.len() < 32
        || !data.starts_with(&[0xec, 0xa5])
        || u16::from_le_bytes([data[2], data[3]]) < 0xc1
    {
        return Err(VERSION.into());
    }
    // MS-DOC FibBase, fEncrypted and fWhichTblStm.
    if data[11] & 1 != 0 {
        return Err(PROTECTED.into());
    }
    r.risks.insert("Review comments, revisions and author data");
    Ok(if data[11] & 2 != 0 {
        "1Table"
    } else {
        "0Table"
    })
}

fn inspect_xls(mut data: &[u8], r: &mut Report) -> Result<()> {
    // BIFF8 workbook globals, then worksheet substreams.
    if data.len() < 12 || !data.starts_with(&[0x09, 0x08]) || data[4..8] != [0, 6, 5, 0] {
        return Err(VERSION.into());
    }
    let mut eof = false;
    let mut sheets = 0;
    while !data.is_empty() {
        if data.starts_with(&[0, 0, 0, 0]) && eof && data.iter().all(|&b| b == 0) {
            break;
        }
        let header = data.get(..4).ok_or(BAD)?;
        let id = u16::from_le_bytes([header[0], header[1]]);
        let len = u16::from_le_bytes([header[2], header[3]]) as usize;
        let body = data.get(4..4 + len).ok_or(BAD)?;
        match id {
            0x002f | 0x00d3 => return Err(PROTECTED.into()), // FilePass or ObProj
            0x001c => {
                r.risks.insert("Comments or comment data");
            }
            0x005c => {
                r.risks.insert("Workbook user record");
            }
            0x0085 => {
                sheets += 1;
                if body.len() < 8 {
                    return Err(BAD.into());
                }
                if body[5] == 1 || body[5] == 6 {
                    return Err(PROTECTED.into());
                }
                if body[4] & 3 != 0 {
                    r.risks.insert("Hidden sheets");
                }
            }
            0x000a => eof = true,
            _ => {}
        }
        data = &data[4 + len..];
    }
    if !eof || sheets == 0 {
        return Err(BAD.into());
    }
    r.risks.insert("Review cell data and revision history");
    Ok(())
}

fn property_group(path: &Path) -> Option<usize> {
    if path.parent()?.parent().is_some() {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    [SUMMARY, DETAILS]
        .iter()
        .position(|item| name.eq_ignore_ascii_case(item))
}
fn read_stream(src: &mut CompoundFile<Cursor<&[u8]>>, entry: &cfb::Entry) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    src.open_stream(entry.path())
        .map_err(|_| BAD)?
        .take(entry.len() + 1)
        .read_to_end(&mut buf)
        .map_err(|_| BAD)?;
    if buf.len() as u64 != entry.len() {
        return Err(BAD.into());
    }
    Ok(buf)
}

pub(super) fn transform(format: Format, input: &[u8]) -> Result<(Vec<u8>, Report)> {
    let mut src = CompoundFile::open(Cursor::new(input)).map_err(|_| BAD)?;
    let mut dst = CompoundFile::create_with_version(src.version(), Cursor::new(Vec::new()))
        .map_err(|_| BAD)?;
    let entries: Vec<_> = src.walk().take(4097).collect();
    if entries.len() > 4096 {
        return Err(LIMIT.into());
    }
    let mut remaining = 192 * M;
    let mut report = Report::default();
    let mut found = false;
    let mut skipped = 0;
    for entry in &entries {
        let path = entry.path();
        let key = entry.name().to_ascii_lowercase();
        if matches!(
            key.as_str(),
            "vba" | "macros" | "_vba_project_cur" | "encryptedpackage" | "encryptioninfo"
        ) || key.contains("digitalsignature")
        {
            return Err(PROTECTED.into());
        }
        if entry.is_storage() {
            if !entry.is_root() {
                dst.create_storage(path).map_err(|_| BAD)?;
                report.risks.insert("Additional document storage");
            }
            dst.set_storage_clsid(path, *entry.clsid())
                .map_err(|_| BAD)?;
        } else {
            remaining = remaining.checked_sub(entry.len()).ok_or(LIMIT)?;
            let data = read_stream(&mut src, entry)?;
            if let Some(group) = property_group(path) {
                count_properties(&data, group, &mut report)?;
                skipped += 1;
                continue;
            }
            if path.parent() == Some(Path::new("/")) {
                match (format, key.as_str()) {
                    (Format::Doc, "worddocument") => {
                        let table = inspect_doc(&data, &mut report)?;
                        if !src.is_stream(table) {
                            return Err(BAD.into());
                        }
                        found = true;
                    }
                    (Format::Xls, "workbook") => {
                        inspect_xls(&data, &mut report)?;
                        found = true;
                    }
                    _ => {}
                }
            }
            dst.create_new_stream(path)
                .and_then(|mut stream| stream.write_all(&data))
                .map_err(|_| BAD)?;
        }
        dst.set_state_bits(path, entry.state_bits())
            .map_err(|_| BAD)?;
    }
    if !found {
        return Err(VERSION.into());
    }
    dst.flush().map_err(|_| VERIFY)?;
    let result = dst.into_inner().into_inner();
    let mut check =
        CompoundFile::open_strict(Cursor::new(result.as_slice())).map_err(|_| VERIFY)?;
    if check.walk().count() + skipped != entries.len() {
        return Err(VERIFY.into());
    }
    for entry in &entries {
        let path = entry.path();
        if property_group(path).is_some() {
            if check.exists(path) {
                return Err(VERIFY.into());
            }
            continue;
        }
        let saved = check.entry(path).map_err(|_| VERIFY)?;
        if entry.is_stream() != saved.is_stream()
            || entry.state_bits() != saved.state_bits()
            || entry.clsid() != saved.clsid()
            || (entry.is_stream()
                && read_stream(&mut src, entry)? != read_stream(&mut check, &saved)?)
        {
            return Err(VERIFY.into());
        }
    }
    Ok((result, report))
}
