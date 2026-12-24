use std::collections::HashMap;

use crate::gc::GcHeap;
use crate::object::{Obj, Value};

pub fn call_report(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "csv" => {
            if args.len() != 2 {
                return Err("report.csv(filename, rows) expects 2 inputs.".to_string());
            }
            let filename = args[0].display(heap);
            let rows = extract_rows(heap, args[1])?;
            let csv_bytes = build_csv(&rows).into_bytes();
            Ok(build_download_response(
                heap,
                &filename,
                "text/csv; charset=utf-8",
                csv_bytes,
            ))
        }
        "excel" => {
            if args.len() < 2 || args.len() > 3 {
                return Err("report.excel(filename, rows, [options]) expects 2 or 3 inputs.".to_string());
            }
            let filename = args[0].display(heap);
            let rows = extract_rows(heap, args[1])?;
            let sheet_name = args
                .get(2)
                .and_then(|v| get_record_str(heap, *v, "sheetName"))
                .unwrap_or_else(|| "Sheet1".to_string());
            let xlsx_bytes = build_xlsx(&sheet_name, &rows);
            Ok(build_download_response(
                heap,
                &filename,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                xlsx_bytes,
            ))
        }
        "pdf" => {
            if args.len() != 2 {
                return Err("report.pdf(filename, options) expects 2 inputs.".to_string());
            }
            let filename = args[0].display(heap);
            let opts = args[1];
            let title = get_record_str(heap, opts, "title").unwrap_or_else(|| "Report".to_string());
            let watermark = get_record_str(heap, opts, "watermark");
            let headers = get_record_val(heap, opts, "headers")
                .map(|v| extract_row(heap, v))
                .transpose()?;
            let rows = match get_record_val(heap, opts, "rows") {
                Some(v) => extract_rows(heap, v)?,
                None => Vec::new(),
            };
            let pdf_bytes = build_pdf(&title, headers.as_deref(), &rows, watermark.as_deref());
            Ok(build_download_response(
                heap,
                &filename,
                "application/pdf",
                pdf_bytes,
            ))
        }
        "fromTemplate" => {
            if args.len() < 2 {
                return Err("report.fromTemplate(templatePath, data, [options]) expects at least 2 inputs.".to_string());
            }
            let rel_path = args[0].display(heap);
            if rel_path.contains("..") || rel_path.contains('\0') || rel_path.starts_with('/') {
                return Err(format!("AccessError: Unsafe template path '{}'.", rel_path));
            }
            let full = std::path::Path::new("resources").join(&rel_path);
            let raw_tpl = std::fs::read_to_string(&full)
                .map_err(|e| format!("Could not read report template '{}': {}", full.display(), e))?;
            let data = args[1];
            let opts = args.get(2).copied();

            let format = opts
                .and_then(|o| get_record_str(heap, o, "format"))
                .unwrap_or_else(|| "pdf".to_string())
                .to_ascii_lowercase();
            let landscape = opts
                .and_then(|o| get_record_bool(heap, o, "landscape"))
                .unwrap_or(false);
            let watermark = opts
                .and_then(|o| get_record_str(heap, o, "watermark"))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && s != "null");

            let rendered_html = render_report_template(heap, &raw_tpl, data);
            if format == "html" {
                return Ok(build_download_response(
                    heap,
                    "report.html",
                    "text/html; charset=utf-8",
                    rendered_html.into_bytes(),
                ));
            }

            let lines = extract_report_lines_from_html(&rendered_html);
            let title = opts
                .and_then(|o| get_record_str(heap, o, "title"))
                .unwrap_or_else(|| "Report".to_string());
            let pdf_bytes = build_pdf_ex(&title, None, &lines, watermark.as_deref(), landscape);
            Ok(build_download_response(
                heap,
                "report.pdf",
                "application/pdf",
                pdf_bytes,
            ))
        }
        _ => Err(format!("Unknown report method '{}'.", method)),
    }
}

fn build_download_response(
    heap: &mut GcHeap,
    filename: &str,
    content_type: &str,
    bytes: Vec<u8>,
) -> Value {
    let safe_name = filename.replace('"', "");
    let mut headers = HashMap::new();
    headers.insert(
        "Content-Disposition".to_string(),
        heap.alloc_string(format!("attachment; filename=\"{}\"", safe_name)),
    );
    let mut resp = HashMap::new();
    resp.insert("__xiao_resp".to_string(), Value::Bool(true));
    resp.insert("status".to_string(), Value::Int(200));
    resp.insert("contentType".to_string(), heap.alloc_string(content_type));
    if content_type.starts_with("text/") {
        resp.insert(
            "body".to_string(),
            heap.alloc_string(String::from_utf8_lossy(&bytes).to_string()),
        );
    }
    resp.insert(
        "bodyBytes".to_string(),
        Value::Obj(heap.alloc(Obj::Bytes(bytes))),
    );
    resp.insert("headers".to_string(), heap.alloc_record(headers));
    heap.alloc_record(resp)
}

fn get_record_val(heap: &GcHeap, rec: Value, key: &str) -> Option<Value> {
    match rec {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::Record(m)) => m.get(key).copied(),
            _ => None,
        },
        _ => None,
    }
}

fn get_record_str(heap: &GcHeap, rec: Value, key: &str) -> Option<String> {
    get_record_val(heap, rec, key).map(|v| v.display(heap))
}

fn extract_rows(heap: &GcHeap, val: Value) -> Result<Vec<Vec<String>>, String> {
    let items = match val {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::List(l)) => l.clone(),
            _ => return Err("Report rows must be a list.".to_string()),
        },
        _ => return Err("Report rows must be a list.".to_string()),
    };
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let first_is_record = matches!(
        items[0],
        Value::Obj(id) if matches!(heap.get(id), Some(Obj::Record(_)))
    );
    if first_is_record {
        let mut keys: Vec<String> = match items[0] {
            Value::Obj(id) => match heap.get(id) {
                Some(Obj::Record(m)) => m.keys().cloned().collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        keys.sort();
        let mut out = vec![keys.clone()];
        for item in items {
            if let Value::Obj(id) = item {
                if let Some(Obj::Record(m)) = heap.get(id) {
                    let row = keys
                        .iter()
                        .map(|k| m.get(k).map(|v| v.display(heap)).unwrap_or_default())
                        .collect();
                    out.push(row);
                }
            }
        }
        Ok(out)
    } else {
        let mut out = Vec::new();
        for item in items {
            out.push(extract_row(heap, item)?);
        }
        Ok(out)
    }
}

fn extract_row(heap: &GcHeap, val: Value) -> Result<Vec<String>, String> {
    match val {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::List(l)) => Ok(l.iter().map(|v| v.display(heap)).collect()),
            _ => Ok(vec![val.display(heap)]),
        },
        _ => Ok(vec![val.display(heap)]),
    }
}

fn build_csv(rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for row in rows {
        let escaped: Vec<String> = row
            .iter()
            .map(|cell| {
                if cell.contains(',') || cell.contains('"') || cell.contains('\n') || cell.contains('\r') {
                    format!("\"{}\"", cell.replace('"', "\"\""))
                } else {
                    cell.clone()
                }
            })
            .collect();
        out.push_str(&escaped.join(","));
        out.push_str("\r\n");
    }
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn col_letter(idx: usize) -> String {
    let mut n = idx + 1;
    let mut s = String::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        s.insert(0, (b'A' + rem as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

fn build_xlsx(sheet_name: &str, rows: &[Vec<String>]) -> Vec<u8> {
    let safe_sheet = xml_escape(sheet_name);
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
</Types>"#;

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

    let workbook_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="{}" sheetId="1" r:id="rId1"/>
  </sheets>
</workbook>"#,
        safe_sheet
    );

    let wb_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;

    let styles_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <fonts count="2">
    <font><sz val="11"/><name val="Calibri"/></font>
    <font><b/><sz val="11"/><name val="Calibri"/></font>
  </fonts>
  <fills count="1"><fill><patternFill patternType="none"/></fill></fills>
  <borders count="1"><border/></borders>
  <cellXfs count="2">
    <xf fontId="0" fillId="0" borderId="0"/>
    <xf fontId="1" fillId="0" borderId="0" applyFont="1"/>
  </cellXfs>
</styleSheet>"#;

    let mut sheet_rows = String::new();
    for (r_idx, row) in rows.iter().enumerate() {
        let row_num = r_idx + 1;
        let style_attr = if r_idx == 0 { " s=\"1\"" } else { "" };
        sheet_rows.push_str(&format!("<row r=\"{}\">", row_num));
        for (c_idx, cell) in row.iter().enumerate() {
            let cell_ref = format!("{}{}", col_letter(c_idx), row_num);
            sheet_rows.push_str(&format!(
                "<c r=\"{}\" t=\"inlineStr\"{}><is><t>{}</t></is></c>",
                cell_ref,
                style_attr,
                xml_escape(cell)
            ));
        }
        sheet_rows.push_str("</row>");
    }

    let sheet_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>{}</sheetData>
</worksheet>"#,
        sheet_rows
    );

    let entries: [(&str, &[u8]); 6] = [
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("xl/workbook.xml", workbook_xml.as_bytes()),
        ("xl/_rels/workbook.xml.rels", wb_rels.as_bytes()),
        ("xl/styles.xml", styles_xml.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet_xml.as_bytes()),
    ];
    build_stored_zip(&entries)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn pdf_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

fn build_pdf(
    title: &str,
    headers: Option<&[String]>,
    rows: &[Vec<String>],
    watermark: Option<&str>,
) -> Vec<u8> {
    build_pdf_ex(title, headers, rows, watermark, false)
}

fn get_record_bool(heap: &GcHeap, val: Value, key: &str) -> Option<bool> {
    if let Value::Obj(id) = val {
        if let Some(Obj::Record(m)) = heap.get(id) {
            if let Some(Value::Bool(b)) = m.get(key) {
                return Some(*b);
            }
        }
    }
    None
}

fn render_report_template(heap: &GcHeap, tpl: &str, data: Value) -> String {
    let mut working = tpl.to_string();
    // Process {{#each key}}...{{/each}} loops
    while let Some(start_tag) = working.find("{{#each ") {
        if let Some(tag_end) = working[start_tag..].find("}}") {
            let list_key = working[start_tag + 8..start_tag + tag_end].trim().to_string();
            let body_start = start_tag + tag_end + 2;
            if let Some(end_rel) = working[body_start..].find("{{/each}}") {
                let loop_body = &working[body_start..body_start + end_rel];
                let after = body_start + end_rel + 9;
                let mut expanded = String::new();
                if let Value::Obj(id) = data {
                    if let Some(Obj::Record(m)) = heap.get(id) {
                        if let Some(Value::Obj(lid)) = m.get(&list_key) {
                            if let Some(Obj::List(items)) = heap.get(*lid) {
                                for item in items {
                                    expanded.push_str(&replace_placeholders_html(heap, loop_body, *item));
                                }
                            }
                        }
                    }
                }
                working = format!("{}{}{}", &working[..start_tag], expanded, &working[after..]);
                continue;
            }
        }
        break;
    }
    replace_placeholders_html(heap, &working, data)
}

fn replace_placeholders_html(heap: &GcHeap, input: &str, data: Value) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '{' && chars[i + 1] == '{' {
            if let Some(end_rel) = chars[i + 2..].windows(2).position(|w| w == ['}', '}']) {
                let raw_key: String = chars[i + 2..i + 2 + end_rel].iter().collect();
                let key = raw_key.trim().trim_start_matches("this.");
                let val_str = lookup_val(heap, data, key).unwrap_or_default();
                out.push_str(&crate::auth::escape_html(&val_str));
                i += 2 + end_rel + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn lookup_val(heap: &GcHeap, data: Value, key_path: &str) -> Option<String> {
    let mut cur = data;
    for part in key_path.split('.') {
        cur = match cur {
            Value::Obj(id) => match heap.get(id) {
                Some(Obj::Record(m)) => m.get(part).copied()?,
                Some(Obj::Instance(inst)) => inst.fields.get(part).copied()?,
                _ => return None,
            },
            _ => return None,
        };
    }
    Some(cur.display(heap))
}

fn extract_report_lines_from_html(html: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut in_tag = false;
    let mut cur = String::new();
    for ch in html.chars() {
        match ch {
            '<' => {
                in_tag = true;
                cur.push(' ');
            }
            '>' => in_tag = false,
            '\n' | '\r' if !in_tag => {
                let t = cur.split_whitespace().collect::<Vec<_>>().join(" ");
                if !t.is_empty() {
                    out.push(vec![t]);
                }
                cur.clear();
            }
            _ if !in_tag => cur.push(ch),
            _ => {}
        }
    }
    let t = cur.split_whitespace().collect::<Vec<_>>().join(" ");
    if !t.is_empty() {
        out.push(vec![t]);
    }
    out
}

fn build_pdf_ex(
    title: &str,
    headers: Option<&[String]>,
    rows: &[Vec<String>],
    watermark: Option<&str>,
    landscape: bool,
) -> Vec<u8> {
    let (page_w, page_h) = if landscape { (792i32, 612i32) } else { (612i32, 792i32) };
    let max_rows_per_page = ((page_h - 140) / 16).max(5) as usize;
    let chunks: Vec<&[Vec<String>]> = if rows.is_empty() {
        vec![&[]]
    } else {
        rows.chunks(max_rows_per_page).collect()
    };
    let total_pages = chunks.len();
    let mut page_streams = Vec::with_capacity(total_pages);

    for (page_idx, chunk) in chunks.iter().enumerate() {
        let mut stream_ops = String::new();
        if let Some(wm) = watermark {
            if !wm.trim().is_empty() {
                stream_ops.push_str(&format!(
                    "BT /F1 36 Tf 0.85 0.85 0.85 rg {} {} Td ({}) Tj ET\n",
                    page_w / 5,
                    page_h / 2,
                    pdf_escape(wm)
                ));
            }
        }
        stream_ops.push_str(&format!(
            "BT /F2 18 Tf 0 0 0 rg 50 {} Td ({}) Tj ET\n",
            page_h - 32,
            pdf_escape(title)
        ));

        let mut y = page_h - 62;
        if let Some(h) = headers {
            let line = h.join("  |  ");
            stream_ops.push_str(&format!(
                "BT /F2 11 Tf 0 0 0 rg 50 {} Td ({}) Tj ET\n",
                y,
                pdf_escape(&line)
            ));
            y -= 20;
        }
        for row in *chunk {
            let line = row.join("  |  ");
            stream_ops.push_str(&format!(
                "BT /F1 10 Tf 0 0 0 rg 50 {} Td ({}) Tj ET\n",
                y,
                pdf_escape(&line)
            ));
            y -= 16;
        }
        stream_ops.push_str(&format!(
            "BT /F1 9 Tf 0.4 0.4 0.4 rg 50 24 Td (Page {} of {}) Tj ET\n",
            page_idx + 1,
            total_pages
        ));
        page_streams.push(stream_ops);
    }

    let mut objects = Vec::new();
    objects.push("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_string());
    let mut kids = Vec::new();
    for i in 0..total_pages {
        kids.push(format!("{} 0 R", 5 + i * 2));
    }
    objects.push(format!(
        "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n",
        kids.join(" "),
        total_pages
    ));
    objects.push("3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_string());
    objects.push("4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>\nendobj\n".to_string());

    for (i, stream_ops) in page_streams.iter().enumerate() {
        let page_obj_id = 5 + i * 2;
        let content_obj_id = 6 + i * 2;
        objects.push(format!(
            "{} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>\nendobj\n",
            page_obj_id, page_w, page_h, content_obj_id
        ));
        objects.push(format!(
            "{} 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            content_obj_id,
            stream_ops.len(),
            stream_ops
        ));
    }

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = vec![0usize];
    for obj in &objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            offsets.len(),
            xref_pos
        )
        .as_bytes(),
    );
    pdf
}
