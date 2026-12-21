//! A portable Word document embeds the same illustrations that go to Feishu.
//! Online generation reads the live template and the individual PNGs.
use super::*;
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Clone)]
pub(super) struct Row {
    pub(super) path: PathBuf,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) name: String,
    pub(super) count: usize,
    pub(super) note: String,
}
pub(super) fn screenshot(
    art: &Art,
    doc: &Doc,
    group: &Group,
    form: &Form,
    path: &Path,
) -> Result<Row> {
    let (width, height) = layerink::project::export_detail(path, art, doc)?;
    Ok(Row {
        path: path.into(),
        width,
        height,
        name: group.name.clone(),
        count: group.layers.len(),
        note: form
            .notes
            .get(&group.key)
            .cloned()
            .unwrap_or_else(|| group.detail()),
    })
}

pub(super) fn esc(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
fn run(text: &str, size: u32, bold: bool, color: &str) -> String {
    let weight = if bold { "<w:b/>" } else { "" };
    let text = esc(text).replace('\n', r#"</w:t><w:br/><w:t xml:space="preserve">"#);
    format!(
        r#"<w:r><w:rPr><w:rFonts w:ascii="Calibri" w:eastAsia="Microsoft YaHei"/>{weight}<w:color w:val="{color}"/><w:sz w:val="{size}"/></w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#
    )
}
fn p(text: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:spacing w:before="50" w:after="75"/></w:pPr>{}</w:p>"#,
        run(text, 21, false, "273142")
    )
}
fn heading(text: &str, level: u8) -> String {
    let size = [36, 28, 24][level as usize];
    format!(
        r#"<w:p><w:pPr><w:keepNext/><w:spacing w:before="220" w:after="130"/><w:outlineLvl w:val="{level}"/></w:pPr>{}</w:p>"#,
        run(text, size, true, "243455")
    )
}
fn cells(widths: &[u32], cells: &[String], header: bool) -> String {
    let mut s = String::from("<w:tr><w:trPr><w:cantSplit/>");
    if header {
        s.push_str("<w:tblHeader/>");
    }
    s.push_str("</w:trPr>");
    let fill = if header { "E7EFFC" } else { "FFFFFF" };
    for (width, body) in widths.iter().zip(cells) {
        s.push_str(&format!(r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/><w:shd w:fill="{fill}"/><w:vAlign w:val="center"/></w:tcPr>{body}</w:tc>"#));
    }
    s + "</w:tr>"
}
fn table(widths: &[u32], labels: &[&str]) -> String {
    let mut s = String::from(r#"<w:tbl><w:tblPr><w:tblW w:w="10400" w:type="dxa"/><w:tblBorders>"#);
    for n in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        s.push_str(&format!(
            r#"<w:{n} w:val="single" w:sz="5" w:color="D4DDE9"/>"#
        ));
    }
    s.push_str(r#"</w:tblBorders><w:tblLayout w:type="fixed"/><w:tblCellMar>"#);
    for n in ["top", "left", "bottom", "right"] {
        s.push_str(&format!(r#"<w:{n} w:w="90" w:type="dxa"/>"#));
    }
    s.push_str("</w:tblCellMar></w:tblPr><w:tblGrid>");
    for w in widths {
        s.push_str(&format!(r#"<w:gridCol w:w="{w}"/>"#));
    }
    s.push_str("</w:tblGrid>");
    let heads = labels
        .iter()
        .map(|l| format!("<w:p>{}</w:p>", run(l, 21, true, "234675")))
        .collect::<Vec<_>>();
    s + &cells(widths, &heads, true)
}
fn illustration(row: &Row, i: usize) -> String {
    let scale = (2630000. / row.width as f64).min(2170000. / row.height as f64);
    let (cx, cy) = (
        (row.width as f64 * scale).round().max(1.) as u64,
        (row.height as f64 * scale).round().max(1.) as u64,
    );
    let name = esc(&row.name);
    format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{i}" name="图{i}" descr="{name}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{i}" name="group{i}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="img{i}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

pub(super) fn write(file: &Path, form: &Form, rows: &[Row]) -> Result<()> {
    let mut archive = ZipWriter::new(fs::File::create_new(file)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut text_part = |name: &str, body: &str| -> Result<()> {
        archive.start_file(name, options)?;
        archive.write_all(XML.as_bytes())?;
        archive.write_all(body.as_bytes())?;
        Ok(())
    };
    text_part(
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
    )?;
    let rels =
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
    text_part(
        "_rels/.rels",
        &format!(
            r#"{rels}<Relationship Id="main" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#
        ),
    )?;
    let mut links = String::from(rels);
    let mut body = format!(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="{REL}" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body>"#
    );
    body += &heading(&form.title, 0);
    body += &heading("必填信息", 1);
    let link = form.link.trim();
    if !link.is_empty() {
        ensure!(
            link.starts_with("https://") || link.starts_with("http://"),
            "请填写完整的项目链接"
        );
        links += &format!(
            r#"<Relationship Id="project" Type="{REL}/hyperlink" Target="{}" TargetMode="External"/>"#,
            esc(link)
        );
        body += &format!(
            r#"<w:p>{}<w:hyperlink r:id="project">{}</w:hyperlink></w:p>"#,
            run("对应项目需求汇总表　", 21, true, "273142"),
            run(link, 21, false, "2458C5")
        );
    } else {
        body += &p("对应项目需求汇总表　待补链接");
    }
    let psd = form
        .psd
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "待补单张 PSD".to_owned());
    body += &p(&format!("画好分层说明的图绘　{psd}"));
    let due = if form.deadline.trim().is_empty() {
        "待补时间"
    } else {
        form.deadline.trim()
    };
    body += &p(&format!("期望回收时间　{due}"));
    body += &heading("拆分要求（面向图绘组）", 1);
    body += &heading("图层处理", 2);
    let rule_widths = [2620, 7780];
    body += &table(&rule_widths, &["要求", "说明"]);
    for (key, desc) in [
        (
            "线稿、上色和光影",
            "合并到对应部件。需要保留混合模式的调色和特效层放入同组。",
        ),
        (
            "遮挡与补全",
            "按结构补齐被遮挡的部位，保证部件移动后不露缺口。",
        ),
        ("边缘清理", "清除多余笔画，检查头发与眼睛等交叠处。"),
        (
            "眼部结构",
            "画面涉及眼睛时，按表中标注区分眉、上下眼睑、眼球与眼白。",
        ),
        ("笔触与材质", "补绘边缘时延续原画的纹理、明暗和笔触。"),
        (
            "阴影",
            "阴影单独拆成纯色层，与部件同组。移除阴影后补齐底色，头发投影按发束拆分。",
        ),
        ("彩线", "对照分组截图检查边界，避免线条重叠影响辨识。"),
    ] {
        body += &cells(&rule_widths, &[p(key), p(desc)], false);
    }
    body += "</w:tbl>";
    body += &heading("图层整理", 2);
    body += &p(
        "每个部件单独成层，按备注命名。未指定名称时使用部位名加序号。同一部位归组，按遮挡关系排列层序。",
    );
    body += &heading("检查交付", 2);
    body += &p(
        "在透明底检查边缘，再与原图对照，排查漏拆、错合和意外改动。文件按“原文件名-拆分-年月日-迭代说明”命名。",
    );
    body += &heading("拆分说明（面向动态组、后期组）", 1);
    let total: usize = rows.iter().map(|r| r.count).sum();
    body += &p(&format!(
        "共 {} 组、{total} 层。每张图仅显示该组彩线，层数按图层计。",
        rows.len()
    ));
    let widths = [740, 4420, 1480, 760, 3000];
    body += &table(&widths, &["序号", "拆分说明截图", "部位", "层数", "备注"]);
    for (index, row) in rows.iter().enumerate() {
        let i = index + 1;
        links += &format!(
            r#"<Relationship Id="img{i}" Type="{REL}/image" Target="media/group{i}.png"/>"#
        );
        body += &cells(
            &widths,
            &[
                p(&i.to_string()),
                illustration(row, i),
                p(&row.name),
                p(&row.count.to_string()),
                p(&row.note),
            ],
            false,
        );
    }
    body += "</w:tbl>";
    body += &p("图绘组交付前请核对图层命名、层序与补绘范围。");
    body += r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="780" w:right="750" w:bottom="780" w:left="750" w:header="360" w:footer="360" w:gutter="0"/></w:sectPr></w:body></w:document>"#;
    links += "</Relationships>";
    text_part("word/_rels/document.xml.rels", &links)?;
    text_part("word/document.xml", &body)?;
    for (idx, row) in rows.iter().enumerate() {
        archive.start_file(format!("word/media/group{}.png", idx + 1), options)?;
        std::io::copy(&mut fs::File::open(&row.path)?, &mut archive)?;
    }
    archive.finish()?.sync_all()?;
    Ok(())
}
