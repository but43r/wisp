use crate::clean::*;
use std::{
    fs,
    io::{Cursor, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use zip::{write::SimpleFileOptions, ZipWriter};
const DOC: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Synthetic text</w:t></w:r><w:ins w:author="Editor" w:id="1"><w:r><w:t>!</w:t></w:r></w:ins></w:p></w:body></w:document>"#;
fn sample(path: &Path, document: &str, extra: &str) {
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, txt) in [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/><Override PartName="/docProps/custom.xml" ContentType="application/vnd.openxmlformats-officedocument.custom-properties+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="r2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="r3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/><Relationship Id="r4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties" Target="docProps/custom.xml"/></Relationships>"#,
        ),
        (
            "docProps/core.xml",
            r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:d="http://purl.org/dc/elements/1.1/"><d:creator>Private</d:creator><d:title>Private</d:title></cp:coreProperties>"#,
        ),
        (
            "docProps/app.xml",
            r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Company>Private</Company></Properties>"#,
        ),
        (
            "docProps/custom.xml",
            r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="2" name="Private"><vt:lpwstr>Private</vt:lpwstr></property></Properties>"#,
        ),
        ("word/document.xml", document),
        (
            extra,
            r#"<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:author="Author" w:id="0"/></w:comments>"#,
        ),
    ] {
        if name.is_empty() {
            continue;
        }
        w.start_file(name, SimpleFileOptions::default()).unwrap();
        w.write_all(txt.as_bytes()).unwrap();
    }
    fs::write(path, w.finish().unwrap().into_inner()).unwrap();
}
#[test]
fn copy_and_replace() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("Report - Δ.DOCX");
    let q = t.path().join("Copy ✓.docx");
    sample(&p, DOC, "word/comments.xml");
    let old = fs::read(&p).unwrap();
    let j = Job::load(p.clone()).unwrap();
    assert_eq!(j.report.counts, [2, 1, 1]);
    assert!(j.report.risks.contains("Tracked changes"));
    assert!(j.report.risks.contains("Comments or comment data"));
    j.save(Some(&q)).unwrap();
    assert_eq!(fs::read(&p).unwrap(), old);
    assert!(j.save(Some(&q)).is_err());
    assert!(j.save(Some(&p)).is_err());
    let c = Job::load(q.clone()).unwrap();
    assert_eq!(c.report.total(), 0);
    assert_eq!(c.report.risks, j.report.risks);
    j.save(None).unwrap();
    assert_eq!(fs::read(q).unwrap(), fs::read(p).unwrap());
}
#[test]
fn stale_or_locked() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("a.docx");
    sample(&p, DOC, "");
    let job = Job::load(p.clone()).unwrap();
    let old = fs::read(&p).unwrap();
    let lock = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&p)
        .unwrap();
    assert!(job.save(None).is_err());
    drop(lock);
    assert_eq!(old, fs::read(&p).unwrap());
    fs::write(&p, b"changed").unwrap();
    assert!(job.save(None).is_err());
    assert_eq!(fs::read(&p).unwrap(), b"changed");
    assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
}
#[test]
fn invalid() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("a.docx");
    assert!(Job::load(t.path().join("other.txt"))
        .err()
        .unwrap()
        .contains("DOCX"));
    for (d, e) in [
        (DOC, "../escape"),
        (DOC, "_xmlsignatures/sig1.xml"),
        ("<invalid", ""),
        (DOC, "WORD/DOCUMENT.xml"),
    ] {
        sample(&p, d, e);
        assert!(Job::load(p.clone()).is_err());
    }
    fs::write(&p, b"broken").unwrap();
    assert!(Job::load(p).is_err());
}
#[test]
#[ignore]
fn integration_fixture() {
    let path = std::path::PathBuf::from(std::env::var_os("WISP_TEST_DIR").unwrap());
    let input = path.join("sample.docx");
    sample(&input, DOC, "");
    Job::load(input)
        .unwrap()
        .save(Some(&path.join("result.docx")))
        .unwrap();
}
#[test]
fn replacement_needs_a_separate_click() {
    use crate::ui::{hit, Hit, View};
    let ready = View::Ready("Project brief.docx".into(), 20, String::new());
    let confirm = View::Confirm("Project brief.docx".into());
    for x in 0..372 {
        if hit(&ready, x, 143) == Hit::Replace {
            assert_ne!(hit(&confirm, x, 143), Hit::Commit);
        }
    }
    assert_eq!(hit(&confirm, 168, 143), Hit::Back);
    assert_eq!(hit(&confirm, 347, 25), Hit::Back);
    assert_eq!(hit(&confirm, 290, 143), Hit::Commit);
    let mut report = Report::default();
    report.risks.extend(["A", "B", "C", "D", "E", "F"]);
    assert_eq!(hit(&View::Report(report.clone(), 0), 143, 260), Hit::Next);
    assert_eq!(hit(&View::Report(report, 1), 37, 260), Hit::Prev);
}
#[test]
#[ignore]
fn render_preview() {
    use crate::ui::*;
    use tiny_skia::*;
    let folder = std::path::PathBuf::from(std::env::var_os("WISP_TEST_DIR").unwrap());
    let fonts = Fonts::load().unwrap();
    let report = crate::clean::Report {
        counts: [0, 20, 0],
        risks: ["Custom XML"].into_iter().collect(),
    };
    for (view, path) in [
        (
            View::Confirm("Project brief.docx".into()),
            "Wisp-replace.png",
        ),
        (View::Report(report, 0), "Wisp-report.png"),
        (View::About, "Wisp-about.png"),
    ] {
        render(&fonts, 2., &view, "Ctrl + Alt + M", Hit::None, 0., false)
            .save_png(folder.join(path))
            .unwrap();
    }
    let mut sheet = Pixmap::new(1664, 1116).unwrap();
    sheet.fill(Color::from_rgba8(223, 226, 229, 255));
    let views = [
        View::Idle,
        View::Idle,
        View::Idle,
        View::Ready(
            "Project brief.docx".into(),
            17,
            "Comments and tracked changes remain".into(),
        ),
        View::Saved("Project brief - Wisp.docx".into(), false),
        View::Error("Choose a DOCX, DOC, XLSX or XLS file.".into()),
        View::Keys(String::new()),
    ];
    let origins = [
        (-165, -77),
        (338, -77),
        (929, -77),
        (20, 247),
        (836, 247),
        (20, 669),
        (836, 669),
    ];
    for (i, (v, (x, y))) in views.iter().zip(origins).enumerate() {
        let panel = render(
            &fonts,
            2.,
            v,
            "Ctrl + Alt + M",
            Hit::None,
            if i == 1 || i == 2 { 1. } else { 0. },
            i == 2,
        );
        sheet.draw_pixmap(
            x,
            y,
            panel.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    sheet.save_png(folder.join("Wisp-preview.png")).unwrap();
    let idle = render(
        &fonts,
        1.,
        &View::Idle,
        "Ctrl + Alt + M",
        Hit::None,
        0.,
        false,
    );
    idle.clone_rect(IntRect::from_xywh(107, 65, 190, 80).unwrap())
        .unwrap()
        .save_png(folder.join("Wisp-capsule.png"))
        .unwrap();
    crate::mark::mark(16)
        .save_png(folder.join("small.png"))
        .unwrap();
    crate::mark::mark(256)
        .save_png(folder.join("Wisp.png"))
        .unwrap();
}
#[test]
fn shell_drop() {
    use windows::{
        core::PCWSTR,
        Win32::{
            System::{Com::IDataObject, Ole::*},
            UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName},
        },
    };
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("Report Δ.docx");
    sample(&p, DOC, "");
    let path = crate::native::wide(&p);
    unsafe {
        OleInitialize(None).unwrap();
        {
            let shell: IShellItem =
                SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None).unwrap();
            let data: IDataObject = shell.BindToHandler(None, &BHID_DataObject).unwrap();
            let target: IDropTarget = crate::drop_target::Target.into();
            let mut effect = DROPEFFECT_COPY;
            target
                .DragEnter(&data, Default::default(), Default::default(), &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            target
                .DragOver(Default::default(), Default::default(), &mut effect)
                .unwrap();
            target
                .Drop(&data, Default::default(), Default::default(), &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            crate::EVENTS.with(|queue| {
                let mut q = queue.borrow_mut();
                assert!(matches!(q.pop_front(), Some(crate::Event::Drag(true))));
                assert!(matches!(q.pop_front(), Some(crate::Event::Drag(false))));
                assert!(matches!(q.pop_front(),Some(crate::Event::File(file)) if file==p));
            });
        }
        OleUninitialize();
    }
}

#[test]
fn excel_package_keeps_workbook_data() {
    let t = tempfile::tempdir().unwrap();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, xml) in [
        (
            "[Content_Types].xml",
            r#"<Types><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships><Relationship Type="test/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheets><sheet name="Private" state="hidden"/></sheets></workbook>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            "<worksheet><sheetData><row><c><f>A1*2</f></c></row></sheetData></worksheet>",
        ),
        ("xl/comments1.xml", "<comments/>"),
        (
            "docProps/core.xml",
            r#"<coreProperties xmlns="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"><title>Project</title></coreProperties>"#,
        ),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    let path = t.path().join("Book.XLSX");
    fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
    let j = Job::load(path.clone()).unwrap();
    assert_eq!(j.report.counts, [1, 0, 0]);
    assert!(j.report.risks.contains("Hidden sheets"));
    assert!(j.report.risks.contains("Comments or comment data"));
    assert!(j.save(Some(&t.path().join("wrong.docx"))).is_err());
    j.save(None).unwrap();
    assert_eq!(Job::load(path).unwrap().report.total(), 0);
}

fn compound_fixture(path: &Path, streams: &[(&str, &[u8])]) {
    let mut file = cfb::create(path).unwrap();
    for &(name, bytes) in streams {
        file.create_stream(name).unwrap().write_all(bytes).unwrap();
    }
    let mut props = [0u8; 80];
    props[..2].copy_from_slice(&[0xfe, 0xff]);
    props[24] = 1;
    props[44] = 48;
    props[48] = 32;
    props[52] = 1;
    props[56] = 4;
    props[60] = 16;
    props[64] = 30;
    props[68] = 8;
    props[72..79].copy_from_slice(b"Private");
    file.create_stream("\u{5}SummaryInformation")
        .unwrap()
        .write_all(&props)
        .unwrap();
    file.flush().unwrap();
}

#[test]
fn legacy_properties_are_removed_without_stream_changes() {
    let t = tempfile::tempdir().unwrap();
    let mut word = [0u8; 32];
    word[..4].copy_from_slice(&[0xec, 0xa5, 0xc1, 0]);
    let xls = [
        9, 8, 4, 0, 0, 6, 5, 0, 0x85, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 10, 0, 0, 0,
    ];
    let doc = t.path().join("test.doc");
    let book = t.path().join("test.xls");
    compound_fixture(&doc, &[("WordDocument", &word), ("0Table", b"text")]);
    compound_fixture(&book, &[("Workbook", &xls)]);
    for path in [doc, book] {
        let job = Job::load(path.clone()).unwrap();
        assert_eq!(job.report.total(), 1);
        job.save(None).unwrap();
        assert!(!fs::read(&path).unwrap().windows(7).any(|s| s == b"Private"));
        assert_eq!(Job::load(path).unwrap().report.total(), 0);
    }
}

#[test]
fn legacy_rejects_encryption_and_macros() {
    let t = tempfile::tempdir().unwrap();
    let mut word = [0u8; 32];
    word[..4].copy_from_slice(&[0xec, 0xa5, 0xc1, 0]);
    word[11] = 1;
    let p = t.path().join("protected.doc");
    compound_fixture(&p, &[("WordDocument", &word), ("0Table", b"data")]);
    assert!(Job::load(p).is_err());
    let p = t.path().join("protected.xls");
    compound_fixture(
        &p,
        &[("Workbook", &[9, 8, 4, 0, 0, 6, 5, 0, 0x2f, 0, 0, 0])],
    );
    assert!(Job::load(p).is_err());
    word[11] = 0;
    let p = t.path().join("macro.doc");
    compound_fixture(
        &p,
        &[
            ("WordDocument", &word),
            ("0Table", b"data"),
            ("Macros", b""),
        ],
    );
    assert!(Job::load(p).is_err());
}
