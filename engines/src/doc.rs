//! Local document conversion. PDF structure work uses lopdf; rendering and text use PDFium;
//! DOCX/HTML to PDF uses LibreOffice when it's installed (optional engine).

use crate::{bins, ff, proc};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use mm_core::job::DocOp;
use mm_core::ops::pages;
use std::path::{Path, PathBuf};

/// Which optional engines are present.
pub fn engines() -> (bool, bool) {
    let b = bins::get();
    (b.pdfium.is_some(), b.soffice.is_some())
}

fn pdfium() -> Result<pdfium_render::prelude::Pdfium, String> {
    use pdfium_render::prelude::*;
    let dir = bins::get().pdfium.ok_or("PDF rendering needs the PDFium engine, which isn't installed. Reinstall MURAYON Media to restore it.")?;
    let b = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&dir)).map_err(|e| format!("Couldn't load PDFium: {e}"))?;
    Ok(Pdfium::new(b))
}

fn load(p: &Path) -> Result<Document, String> {
    let d = Document::load(p).map_err(|e| format!("Couldn't open {}: {e}", p.file_name().and_then(|n| n.to_str()).unwrap_or("the PDF")))?;
    if d.is_encrypted() {
        return Err("This PDF is password-protected. Remove the password in the app that created it, then try again.".into());
    }
    Ok(d)
}

fn stem(p: &str) -> String {
    Path::new(p).file_stem().and_then(|s| s.to_str()).unwrap_or("document").to_string()
}

/// Run a document operation, writing results into `tmp` (a file path or, for multi-file results, a folder).
pub fn run(op: &DocOp, tmp: &Path, on: &mut dyn FnMut(f32, &str)) -> Result<Vec<String>, String> {
    let mut notes = vec![];
    match op {
        DocOp::PdfToImg { src, fmt, dpi, pages: spec } => {
            use pdfium_render::prelude::*;
            let pd = pdfium()?;
            let doc = pd.load_pdf_from_file(src, None).map_err(|e| format!("Couldn't open the PDF: {e}"))?;
            let total = doc.pages().len() as u32;
            let list = pages(spec, total);
            std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
            let dpi = if *dpi == 0 { 150 } else { (*dpi).min(600) };
            for (i, n) in list.iter().enumerate() {
                let page = doc.pages().get((*n - 1) as u16).map_err(|e| e.to_string())?;
                let w = (page.width().value * dpi as f32 / 72.0).round() as i32;
                let cfg = PdfRenderConfig::new().set_target_width(w).render_form_data(true);
                let img = page.render_with_config(&cfg).map_err(|e| e.to_string())?.as_image();
                let ext = if fmt == "jpg" { "jpg" } else { "png" };
                let path = tmp.join(format!("{}_p{:03}.{ext}", stem(src), n));
                if ext == "jpg" {
                    img.into_rgb8().save_with_format(&path, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
                } else {
                    img.save_with_format(&path, image::ImageFormat::Png).map_err(|e| e.to_string())?;
                }
                on((i + 1) as f32 / list.len() as f32 * 100.0, "Rendering pages");
            }
        }
        DocOp::ImgsToPdf { srcs, page } => {
            let work = tmp.with_extension("imgs");
            std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            imgs_to_pdf(srcs, page, tmp, &work, on)?;
            let _ = std::fs::remove_dir_all(&work);
        }
        DocOp::TextToPdf { src, md } => {
            let raw = std::fs::read(src).map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&raw).into_owned();
            let blocks = if *md { md_blocks(&text) } else { text.lines().map(|l| Block { kind: Bk::P, text: l.to_string() }).collect() };
            let lost = text.chars().filter(|c| win_ansi(*c).is_none() && !c.is_control()).count();
            typeset(&blocks, tmp)?;
            if lost > 0 {
                notes.push(format!("{lost} characters outside the Latin character set were replaced with '?'. Use DOCX/HTML conversion through LibreOffice for full Unicode."));
            }
            if *md {
                notes.push("Markdown is laid out with headings, lists and code blocks; images and tables are shown as text.".into());
            }
            on(100.0, "");
        }
        DocOp::Office { src } => {
            let so = bins::get().soffice.ok_or("DOCX and HTML to PDF need LibreOffice (free). Install it, then restart MURAYON Media.")?;
            let out = tmp.with_extension("office");
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let profile = out.join("profile");
            let url = format!("file:///{}", profile.to_string_lossy().replace('\\', "/").trim_start_matches('/'));
            on(10.0, "Converting with LibreOffice");
            proc::output(proc::bg(&so).arg(format!("-env:UserInstallation={url}")).args(["--headless", "--norestore", "--convert-to", "pdf", "--outdir"]).arg(&out).arg(src)).map_err(|e| format!("LibreOffice couldn't convert this file. {e}"))?;
            let pdf = out.join(format!("{}.pdf", stem(src)));
            std::fs::rename(&pdf, tmp).or_else(|_| std::fs::copy(&pdf, tmp).map(|_| ())).map_err(|_| "LibreOffice didn't produce a PDF.".to_string())?;
            let _ = std::fs::remove_dir_all(&out);
            notes.push("Converted with LibreOffice. Layout can differ slightly from Microsoft Word.".into());
        }
        DocOp::PdfText { src } => {
            let text = match pdfium() {
                Ok(pd) => {
                    let doc = pd.load_pdf_from_file(src, None).map_err(|e| format!("Couldn't open the PDF: {e}"))?;
                    let mut s = String::new();
                    let n = doc.pages().len();
                    for (i, p) in doc.pages().iter().enumerate() {
                        if let Ok(t) = p.text() {
                            s.push_str(&t.all());
                            s.push_str("\n\n");
                        }
                        on((i + 1) as f32 / n.max(1) as f32 * 100.0, "Reading text");
                    }
                    s
                }
                Err(_) => {
                    let d = load(Path::new(src))?;
                    let n: Vec<u32> = d.get_pages().keys().copied().collect();
                    d.extract_text(&n).map_err(|e| e.to_string())?
                }
            };
            if text.trim().is_empty() {
                notes.push("No text layer was found. Scanned PDFs need OCR, which isn't part of MK1.".into());
            }
            std::fs::write(tmp, text).map_err(|e| e.to_string())?;
        }
        DocOp::Merge { srcs } => {
            let mut docs = vec![];
            for (i, s) in srcs.iter().enumerate() {
                docs.push(load(Path::new(s))?);
                on((i + 1) as f32 / srcs.len() as f32 * 60.0, "Reading");
            }
            let mut d = merge(docs)?;
            d.save(tmp).map_err(|e| e.to_string())?;
        }
        DocOp::Split { src, every } => {
            let base = load(Path::new(src))?;
            let total = base.get_pages().len() as u32;
            let every = (*every).max(1);
            std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
            let mut start = 1;
            let mut part = 1;
            while start <= total {
                let end = (start + every - 1).min(total);
                let mut d = base.clone();
                let del: Vec<u32> = (1..=total).filter(|p| *p < start || *p > end).collect();
                d.delete_pages(&del);
                d.prune_objects();
                d.compress();
                d.save(tmp.join(format!("{}_part{:02}.pdf", stem(src), part))).map_err(|e| e.to_string())?;
                on(end as f32 / total as f32 * 100.0, "Splitting");
                start = end + 1;
                part += 1;
            }
        }
        DocOp::Extract { src, pages: spec } => {
            let mut d = load(Path::new(src))?;
            let total = d.get_pages().len() as u32;
            let keep = pages(spec, total);
            if keep.is_empty() {
                return Err(format!("No pages match \"{spec}\". The PDF has {total} pages."));
            }
            let del: Vec<u32> = (1..=total).filter(|p| !keep.contains(p)).collect();
            d.delete_pages(&del);
            d.prune_objects();
            d.compress();
            d.save(tmp).map_err(|e| e.to_string())?;
        }
        DocOp::Compress { src } => {
            let before = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
            let mut d = load(Path::new(src))?;
            d.prune_objects();
            d.delete_zero_length_streams();
            d.compress();
            d.save(tmp).map_err(|e| e.to_string())?;
            let after = std::fs::metadata(tmp).map(|m| m.len()).unwrap_or(0);
            if after >= before {
                std::fs::copy(src, tmp).map_err(|e| e.to_string())?;
                notes.push("This PDF is already compact; the output is an unchanged copy.".into());
            } else {
                notes.push(format!("Reduced by {:.0}% by removing unused objects and compressing streams. Images are not re-compressed.", (1.0 - after as f64 / before.max(1) as f64) * 100.0));
            }
        }
    }
    Ok(notes)
}

fn merge(docs: Vec<Document>) -> Result<Document, String> {
    let mut max_id = 1;
    let mut pages: Vec<(ObjectId, Object)> = vec![];
    let mut objects = std::collections::BTreeMap::new();
    let mut out = Document::with_version("1.5");
    for mut d in docs {
        d.renumber_objects_with(max_id);
        max_id = d.max_id + 1;
        for (_, id) in d.get_pages() {
            if let Ok(o) = d.get_object(id) {
                pages.push((id, o.to_owned()));
            }
        }
        objects.extend(d.objects);
    }
    let mut catalog: Option<(ObjectId, Object)> = None;
    let mut root_pages: Option<(ObjectId, Object)> = None;
    for (id, o) in objects.iter() {
        match o.type_name().unwrap_or(b"") {
            b"Catalog" => catalog = Some((catalog.map(|c| c.0).unwrap_or(*id), o.clone())),
            b"Pages" => {
                if let Ok(dict) = o.as_dict() {
                    let mut dict = dict.clone();
                    if let Some((_, old)) = &root_pages {
                        if let Ok(od) = old.as_dict() {
                            dict.extend(od);
                        }
                    }
                    root_pages = Some((root_pages.as_ref().map(|p| p.0).unwrap_or(*id), Object::Dictionary(dict)));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {}
            _ => {
                out.objects.insert(*id, o.clone());
            }
        }
    }
    let root_pages = root_pages.ok_or("No page tree found in these PDFs.")?;
    let catalog = catalog.ok_or("No catalog found in these PDFs.")?;
    for (id, o) in &pages {
        if let Ok(dict) = o.as_dict() {
            let mut dict = dict.clone();
            dict.set("Parent", root_pages.0);
            out.objects.insert(*id, Object::Dictionary(dict));
        }
    }
    if let Ok(dict) = root_pages.1.as_dict() {
        let mut dict = dict.clone();
        dict.set("Count", pages.len() as u32);
        dict.set("Kids", pages.iter().map(|(id, _)| Object::Reference(*id)).collect::<Vec<_>>());
        out.objects.insert(root_pages.0, Object::Dictionary(dict));
    }
    if let Ok(dict) = catalog.1.as_dict() {
        let mut dict = dict.clone();
        dict.set("Pages", root_pages.0);
        dict.remove(b"Outlines");
        out.objects.insert(catalog.0, Object::Dictionary(dict));
    }
    out.trailer.set("Root", catalog.0);
    out.max_id = out.objects.keys().map(|k| k.0).max().unwrap_or(1);
    out.renumber_objects();
    out.adjust_zero_pages();
    out.compress();
    Ok(out)
}

// ---------- Images to PDF ----------

fn jpeg_info(b: &[u8]) -> Option<(u32, u32, u8)> {
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let m = b[i + 1];
        let len = ((b[i + 2] as usize) << 8) | b[i + 3] as usize;
        if matches!(m, 0xC0 | 0xC1 | 0xC2) {
            let h = ((b[i + 5] as u32) << 8) | b[i + 6] as u32;
            let w = ((b[i + 7] as u32) << 8) | b[i + 8] as u32;
            return Some((w, h, b[i + 9]));
        }
        i += 2 + len;
    }
    None
}

fn imgs_to_pdf(srcs: &[String], page: &str, out: &Path, work: &Path, on: &mut dyn FnMut(f32, &str)) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = vec![];
    for (i, s) in srcs.iter().enumerate() {
        let p = Path::new(s);
        let mut bytes = std::fs::read(p).map_err(|e| e.to_string())?;
        let (stream, w, h) = match jpeg_info(&bytes) {
            Some((w, h, n)) if n == 1 || n == 3 => {
                let cs = if n == 1 { "DeviceGray" } else { "DeviceRGB" };
                let st = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => cs, "BitsPerComponent" => 8, "Filter" => "DCTDecode" }, std::mem::take(&mut bytes));
                (st, w, h)
            }
            _ => {
                let ext = mm_core::fmt::ext_of(p);
                let img = if matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
                    image::load_from_memory(&bytes).map_err(|e| format!("{}: {e}", p.display()))?
                } else {
                    let png = work.join(format!("img{i}.png"));
                    let a: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into(), "-i".into(), s.clone(), "-frames:v".into(), "1".into(), "-y".into(), png.to_string_lossy().into_owned()];
                    ff::quick(&a, work)?;
                    image::open(&png).map_err(|e| e.to_string())?
                };
                let rgb = img.into_rgb8();
                let (w, h) = rgb.dimensions();
                let mut st = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 }, rgb.into_raw());
                let _ = st.compress();
                (st, w, h)
            }
        };
        let img_id = doc.add_object(stream);
        let (pw, ph) = match page {
            "a4" => (595.0, 842.0),
            "letter" => (612.0, 792.0),
            _ => (w as f32 * 0.75, h as f32 * 0.75),
        };
        let (pw, ph) = if page != "fit" && w > h { (ph, pw) } else { (pw, ph) };
        let m = if page == "fit" { 0.0 } else { 36.0 };
        let k = ((pw - 2.0 * m) / w as f32).min((ph - 2.0 * m) / h as f32);
        let (dw, dh) = (w as f32 * k, h as f32 * k);
        let (x, y) = ((pw - dw) / 2.0, (ph - dh) / 2.0);
        let content = Content { operations: vec![Operation::new("q", vec![]), Operation::new("cm", vec![dw.into(), 0.into(), 0.into(), dh.into(), x.into(), y.into()]), Operation::new("Do", vec!["Im0".into()]), Operation::new("Q", vec![])] };
        let cid = doc.add_object(Stream::new(dictionary! {}, content.encode().map_err(|e| e.to_string())?));
        let pid = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), pw.into(), ph.into()], "Contents" => cid, "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => img_id } } });
        kids.push(Object::Reference(pid));
        on((i + 1) as f32 / srcs.len() as f32 * 100.0, "Adding images");
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let cat = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", cat);
    doc.compress();
    doc.save(out).map_err(|e| e.to_string())?;
    Ok(())
}

// ---------- Text and Markdown to PDF ----------

#[derive(Clone, Copy, PartialEq)]
enum Bk {
    H1,
    H2,
    H3,
    P,
    Li,
    Code,
    Rule,
}

struct Block {
    kind: Bk,
    text: String,
}

fn md_blocks(src: &str) -> Vec<Block> {
    use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
    let mut out = vec![];
    let mut cur: Option<(Bk, String)> = None;
    let mut depth = 0usize;
    for ev in Parser::new(src) {
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                cur = Some((match level {
                    HeadingLevel::H1 => Bk::H1,
                    HeadingLevel::H2 => Bk::H2,
                    _ => Bk::H3,
                }, String::new()))
            }
            Event::Start(Tag::Paragraph) => {
                if cur.is_none() {
                    cur = Some((Bk::P, String::new()))
                }
            }
            Event::Start(Tag::List(_)) => depth += 1,
            Event::End(TagEnd::List(_)) => depth = depth.saturating_sub(1),
            Event::Start(Tag::Item) => cur = Some((Bk::Li, "  ".repeat(depth.saturating_sub(1)))),
            Event::Start(Tag::CodeBlock(_)) => cur = Some((Bk::Code, String::new())),
            Event::Text(t) | Event::Code(t) => {
                if let Some((_, s)) = cur.as_mut() {
                    s.push_str(&t);
                } else {
                    cur = Some((Bk::P, t.to_string()));
                }
            }
            Event::SoftBreak => {
                if let Some((_, s)) = cur.as_mut() {
                    s.push(' ');
                }
            }
            Event::HardBreak => {
                if let Some((_, s)) = cur.as_mut() {
                    s.push('\n');
                }
            }
            Event::Rule => out.push(Block { kind: Bk::Rule, text: String::new() }),
            Event::End(TagEnd::Heading(_)) | Event::End(TagEnd::Item) | Event::End(TagEnd::CodeBlock) => {
                if let Some((k, s)) = cur.take() {
                    out.push(Block { kind: k, text: s });
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if let Some((k, s)) = cur.take() {
                    if k == Bk::Li {
                        cur = Some((k, s));
                    } else {
                        out.push(Block { kind: k, text: s });
                    }
                }
            }
            _ => {}
        }
    }
    if let Some((k, s)) = cur {
        out.push(Block { kind: k, text: s });
    }
    out
}

fn win_ansi(c: char) -> Option<u8> {
    let u = c as u32;
    match c {
        '\u{2018}' => Some(0x91),
        '\u{2019}' => Some(0x92),
        '\u{201C}' => Some(0x93),
        '\u{201D}' => Some(0x94),
        '\u{2022}' => Some(0x95),
        '\u{2013}' => Some(0x96),
        '\u{2014}' => Some(0x97),
        '\u{2026}' => Some(0x85),
        '\u{20AC}' => Some(0x80),
        '\u{2122}' => Some(0x99),
        _ if (0x20..0x7F).contains(&u) || (0xA0..=0xFF).contains(&u) => Some(u as u8),
        _ => None,
    }
}

fn enc(s: &str) -> Vec<u8> {
    s.chars().filter(|c| !c.is_control()).map(|c| win_ansi(c).unwrap_or(b'?')).collect()
}

fn char_w(c: char, mono: bool) -> f32 {
    if mono {
        return 0.6;
    }
    match c {
        'i' | 'l' | 'j' | '.' | ',' | '\'' | '|' | '!' | ':' | ';' | 't' | 'f' | 'I' | ' ' => 0.28,
        'm' | 'w' | 'M' | 'W' | '@' => 0.85,
        'A'..='Z' => 0.68,
        _ => 0.54,
    }
}

fn wrap(text: &str, size: f32, width: f32, mono: bool) -> Vec<String> {
    let mut lines = vec![];
    for para in text.split('\n') {
        let mut line = String::new();
        let mut w = 0.0;
        for word in para.split_inclusive(' ') {
            let ww: f32 = word.chars().map(|c| char_w(c, mono) * size).sum();
            if w + ww > width && !line.is_empty() {
                lines.push(line.trim_end().to_string());
                line.clear();
                w = 0.0;
            }
            if ww > width {
                for c in word.chars() {
                    let cw = char_w(c, mono) * size;
                    if w + cw > width {
                        lines.push(std::mem::take(&mut line));
                        w = 0.0;
                    }
                    line.push(c);
                    w += cw;
                }
            } else {
                line.push_str(word);
                w += ww;
            }
        }
        lines.push(line.trim_end().to_string());
    }
    lines
}

fn typeset(blocks: &[Block], out: &Path) -> Result<(), String> {
    let (pw, ph, m) = (595.0f32, 842.0f32, 60.0f32);
    let width = pw - 2.0 * m;
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = |name: &str| dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name, "Encoding" => "WinAnsiEncoding" };
    let f1 = doc.add_object(font("Helvetica"));
    let f2 = doc.add_object(font("Helvetica-Bold"));
    let f3 = doc.add_object(font("Courier"));
    let res = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => f1, "F2" => f2, "F3" => f3 } });
    let mut pages: Vec<Vec<Operation>> = vec![vec![]];
    let mut y = ph - m;
    let line = |ops: &mut Vec<Vec<Operation>>, y: &mut f32, f: &str, size: f32, x: f32, text: &str, lead: f32| {
        if *y - lead < m {
            ops.push(vec![]);
            *y = ph - m;
        }
        *y -= lead;
        let cur = ops.last_mut().unwrap();
        cur.push(Operation::new("BT", vec![]));
        cur.push(Operation::new("Tf", vec![f.into(), size.into()]));
        cur.push(Operation::new("Td", vec![x.into(), (*y).into()]));
        cur.push(Operation::new("Tj", vec![Object::string_literal(enc(text))]));
        cur.push(Operation::new("ET", vec![]));
    };
    for b in blocks {
        let (f, size, lead, x, before, mono) = match b.kind {
            Bk::H1 => ("F2", 20.0, 26.0, m, 10.0, false),
            Bk::H2 => ("F2", 15.5, 21.0, m, 8.0, false),
            Bk::H3 => ("F2", 12.5, 17.0, m, 6.0, false),
            Bk::P => ("F1", 10.5, 15.0, m, 3.0, false),
            Bk::Li => ("F1", 10.5, 15.0, m + 14.0, 1.0, false),
            Bk::Code => ("F3", 9.0, 12.5, m + 8.0, 4.0, true),
            Bk::Rule => ("F1", 10.0, 14.0, m, 4.0, false),
        };
        y -= before;
        if b.kind == Bk::Rule {
            if y - 10.0 < m {
                pages.push(vec![]);
                y = ph - m;
            }
            y -= 7.0;
            let cur = pages.last_mut().unwrap();
            cur.extend([Operation::new("w", vec![0.5.into()]), Operation::new("RG", vec![0.6.into(), 0.6.into(), 0.6.into()]), Operation::new("m", vec![m.into(), y.into()]), Operation::new("l", vec![(pw - m).into(), y.into()]), Operation::new("S", vec![])]);
            y -= 7.0;
            continue;
        }
        let avail = width - (x - m);
        let text = if b.kind == Bk::Li { format!("\u{2022} {}", b.text.trim_start()) } else { b.text.clone() };
        let indent = if b.kind == Bk::Li { b.text.len() - b.text.trim_start().len() } else { 0 } as f32 * 7.0;
        if text.is_empty() && b.kind == Bk::P {
            y -= lead * 0.5;
            continue;
        }
        for l in wrap(&text, size, avail - indent, mono) {
            line(&mut pages, &mut y, f, size, x + indent, &l, lead);
        }
    }
    let mut kids = vec![];
    for ops in pages {
        let c = Content { operations: ops };
        let cid = doc.add_object(Stream::new(dictionary! {}, c.encode().map_err(|e| e.to_string())?));
        let pid = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), pw.into(), ph.into()], "Contents" => cid, "Resources" => res });
        kids.push(Object::Reference(pid));
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let cat = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", cat);
    doc.compress();
    doc.save(out).map_err(|e| e.to_string())?;
    Ok(())
}

/// Page count, used for previews and validation.
pub fn page_count(p: &Path) -> Option<usize> {
    Document::load(p).ok().map(|d| d.get_pages().len())
}

pub fn office_name() -> Option<PathBuf> {
    bins::get().soffice
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn text_and_merge() {
        let d = std::env::temp_dir().join(format!("mm-doc-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let md = d.join("a.md");
        std::fs::write(&md, "# Title\n\nSome *text* that is long enough to wrap around the page width a couple of times to test the wrapping logic.\n\n- one\n- two\n\n```\ncode block\n```\n").unwrap();
        let a = d.join("a.pdf");
        run(&DocOp::TextToPdf { src: md.to_string_lossy().into(), md: true }, &a, &mut |_, _| {}).unwrap();
        assert_eq!(page_count(&a), Some(1));
        let m = d.join("m.pdf");
        run(&DocOp::Merge { srcs: vec![a.to_string_lossy().into(), a.to_string_lossy().into()] }, &m, &mut |_, _| {}).unwrap();
        assert_eq!(page_count(&m), Some(2));
        let x = d.join("x.pdf");
        run(&DocOp::Extract { src: m.to_string_lossy().into(), pages: "2".into() }, &x, &mut |_, _| {}).unwrap();
        assert_eq!(page_count(&x), Some(1));
        let txt = d.join("t.txt");
        run(&DocOp::PdfText { src: a.to_string_lossy().into() }, &txt, &mut |_, _| {}).unwrap();
        std::fs::remove_dir_all(&d).ok();
    }
}
