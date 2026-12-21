//! Keep credentials and authentication in the user's installed Lark CLI.
//! Never retry a create request, even when later image placement or verification fails.
use super::*;
mod access;
mod template;
pub(crate) use access::{Access, Account};
use anyhow::bail;
use serde_json::Value;
use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};
pub(crate) use template::Template;

fn executable() -> Result<PathBuf> {
    let npm = env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("npm/node_modules/@larksuite/cli/bin/lark-cli.exe"));
    let paths = env::var_os("PATH").unwrap_or_default();
    npm.into_iter()
        .chain(
            env::split_paths(&paths)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("lark-cli.exe")),
        )
        .find(|p| p.is_file())
        .context("请先安装并配置飞书 CLI")
}

pub(super) fn installed() -> bool {
    executable().is_ok()
}

fn call(dir: &Path, args: &[&str]) -> Result<Value> {
    invoke(dir, args, None)
}
fn command() -> Result<Command> {
    let mut cmd = Command::new(executable()?);
    cmd.env("LARKSUITE_CLI_NO_UPDATE_NOTIFIER", "1")
        .env("LARKSUITE_CLI_NO_SKILLS_NOTIFIER", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd)
}
fn invoke(dir: &Path, args: &[&str], body: Option<&str>) -> Result<Value> {
    let mut cmd = command()?;
    cmd.current_dir(dir)
        .args(args)
        .args(["--as", "user"])
        .stdin(if body.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().context("无法启动 lark-cli")?;
    if let Some(data) = body {
        child
            .stdin
            .take()
            .context("无法打开飞书输入")?
            .write_all(data.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    let result = serde_json::from_slice::<Value>(&output.stdout)
        .or_else(|_| serde_json::from_slice(&output.stderr))
        .context("未收到飞书确认，请检查本机 lark-cli 登录及文档权限")?;
    if !output.status.success()
        || result["ok"] == false
        || result.get("error").is_some_and(|v| !v.is_null())
    {
        let msg = result["error"]["message"]
            .as_str()
            .unwrap_or("请检查本机 lark-cli 登录和文档权限");
        bail!(
            "飞书操作未成功，{}",
            msg.chars().take(180).collect::<String>()
        );
    }
    Ok(result.get("data").cloned().unwrap_or(result))
}

fn fetch(dir: &Path, id: &str, detail: &str) -> Result<String> {
    let data = call(dir, &["docs", "+fetch", "--doc", id, "--detail", detail])?;
    Ok(format!(
        "<root>{}</root>",
        data["document"]["content"]
            .as_str()
            .context("飞书未返回正文")?
    ))
}
fn text(node: roxmltree::Node<'_, '_>) -> String {
    node.descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect()
}
fn table<'a, 'b>(doc: &'a roxmltree::Document<'b>) -> Result<roxmltree::Node<'a, 'b>> {
    doc.descendants()
        .find(|n| {
            n.has_tag_name("table")
                && n.descendants()
                    .filter(|h| h.has_tag_name("th"))
                    .map(text)
                    .eq(["序号", "拆分说明截图", "部位", "层数", "备注"].map(String::from))
        })
        .context("模板缺少五列拆分说明表，请核对模板链接和列名")
}

// Retain the live template's notices, illustrations, fixed instructions and references.
// Change only the title, the three intake fields and the example rows.
fn populate(xml: &str, r: &Report) -> Result<String> {
    use document::esc;
    let parsed = roxmltree::Document::parse(xml).context("飞书模板格式无法读取")?;
    let title = parsed
        .descendants()
        .find(|n| n.has_tag_name("title"))
        .context("模板缺少标题")?;
    let target = table(&parsed)?;
    let mut replacements = vec![(title.range(), format!("<title>{}</title>", esc(&r.title)))];
    let link = r.link.trim();
    let link = if link.is_empty() {
        "待补".into()
    } else {
        ensure!(
            link.starts_with("https://") || link.starts_with("http://"),
            "项目链接格式不正确"
        );
        format!(r#"<a href="{}">{}</a>"#, esc(link), esc(link))
    };
    let due = if r.deadline.trim().is_empty() {
        "待补".into()
    } else {
        esc(&r.deadline)
    };
    let psd = r
        .psd
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| format!("{}（见文末附件）", esc(&n.to_string_lossy())))
        .unwrap_or_else(|| "待补".into());
    for (label, value) in [
        ("对应项目需求汇总表", link),
        ("画好分层说明的图绘", psd),
        ("期望回收时间", due),
    ] {
        let item = parsed
            .descendants()
            .find(|n| n.has_tag_name("li") && text(*n).trim().starts_with(label))
            .with_context(|| format!("模板缺少字段「{label}」"))?;
        let mut content = xml[item.range()].to_owned();
        let end = content.rfind("</li>").context("模板字段无法读取")?;
        content.insert_str(end, &value);
        replacements.push((item.range(), content));
    }
    let header = target
        .children()
        .find(|n| n.has_tag_name("thead"))
        .context("缺少表头")?;
    let mut body = String::from(
        r#"<table><colgroup><col width="68"/><col width="330"/><col width="142"/><col width="76"/><col width="260"/></colgroup>"#,
    );
    body += &xml[header.range()];
    body += "<tbody>";
    for (index, row) in r.rows.iter().enumerate() {
        let i = index + 1;
        body += "<tr>";
        for value in [
            i.to_string(),
            format!("图 {i:02}"),
            esc(&row.name),
            row.count.to_string(),
            esc(&row.note),
        ] {
            body += &format!(r#"<td vertical-align="middle"><p>{value}</p></td>"#);
        }
        body += "</tr>";
    }
    body += "</tbody></table>";
    replacements.push((target.range(), body));
    replacements.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut result = xml.to_owned();
    let mut limit = result.len();
    for (range, replacement) in replacements {
        ensure!(range.end <= limit, "模板字段重叠");
        limit = range.start;
        result.replace_range(range, &replacement);
    }
    roxmltree::Document::parse(&result)?;
    Ok(result
        .trim_start_matches("<root>")
        .trim_end_matches("</root>")
        .into())
}

fn check_cells(xml: &str, r: &Report, verify: bool) -> Result<Vec<String>> {
    let parsed = roxmltree::Document::parse(xml)?;
    let target = table(&parsed)?;
    let mut anchors = vec![];
    let body = target
        .children()
        .find(|n| n.has_tag_name("tbody"))
        .context("缺少表格行")?;
    for (idx, tr) in body.children().filter(|n| n.has_tag_name("tr")).enumerate() {
        let tds = tr
            .children()
            .filter(|n| n.has_tag_name("td"))
            .collect::<Vec<_>>();
        let expected = r.rows.get(idx).context("表格行数已变化")?;
        ensure!(
            tds.len() == 5
                && text(tds[2]).trim() == expected.name.trim()
                && text(tds[3]) == expected.count.to_string(),
            "第 {} 组部位或层数不匹配",
            idx + 1
        );
        let anchor = tds[1]
            .children()
            .find(|n| n.has_tag_name("p") && text(*n) == format!("图 {:02}", idx + 1))
            .and_then(|n| n.attribute("id"))
            .context("无法定位截图单元格")?;
        let images = tds[1].children().filter(|n| n.has_tag_name("img")).count();
        ensure!(
            images == usize::from(verify),
            "第 {} 组截图数量不匹配",
            idx + 1
        );
        anchors.push(anchor.into());
    }
    ensure!(anchors.len() == r.rows.len(), "拆分说明行数不匹配");
    Ok(anchors)
}
fn place(dir: &Path, id: &str, anchor: &str, row: &document::Row) -> Result<()> {
    let file = row
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .context("文件名无效")?;
    let photo = call(
        dir,
        &[
            "docs",
            "+media-insert",
            "--doc",
            id,
            "--file",
            file,
            "--width",
            "305",
            "--align",
            "center",
        ],
    )?;
    ensure!(photo["document_id"] == id, "返回的文档编号不一致");
    let block = photo["block_id"].as_str().context("图片未返回编号")?;
    let update = call(
        dir,
        &[
            "docs",
            "+update",
            "--doc",
            id,
            "--command",
            "block_move_after",
            "--block-id",
            anchor,
            "--src-block-ids",
            block,
        ],
    )?;
    ensure!(update["result"] == "success", "未能将图片移动到表格内");
    Ok(())
}
fn attach(psd: &Path, url: &str) -> Result<()> {
    let name = psd
        .file_name()
        .and_then(|s| s.to_str())
        .context("PSD 文件名无效")?;
    let dir = psd.parent().context("无法读取 PSD 目录")?;
    ensure!(
        psd.is_file()
            && psd
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("psd")),
        "PSD 不存在或扩展名已更改"
    );
    call(
        dir,
        &[
            "docs",
            "+media-insert",
            "--doc",
            url,
            "--type",
            "file",
            "--file",
            name,
        ],
    )?;
    Ok(())
}

pub(super) fn publish(r: Report) -> Result<Receipt> {
    let account = r.account.as_ref().context("请先登录飞书并授权")?;
    account.recheck()?;
    let dir = r.file.parent().context("找不到文档目录")?;
    let template_url = template::normalize(&account.template)?;
    let template = fetch(dir, &template_url, "simple")
        .context("读取拆分模板失败，请检查飞书登录和模板访问权限")?;
    let xml = populate(&template, &r)?;
    for row in &r.rows {
        ensure!(row.path.is_file(), "缺少截图 {}", row.path.display());
    }
    account.recheck()?;
    let created = invoke(
        dir,
        &["docs", "+create", "--doc-format", "xml", "--content", "-"],
        Some(&xml),
    )?;
    let id = created["document"]["document_id"]
        .as_str()
        .context("未返回飞书编号，请先检查云空间，避免重复创建")?;
    ensure!(
        id.bytes().all(|b| b.is_ascii_alphanumeric())
            && !id.is_empty()
            && template_url.rsplit('/').next() != Some(id),
        "新建文档编号无效"
    );
    let url = created["document"]["url"]
        .as_str()
        .filter(|s| s.starts_with("https://") && s.ends_with(id))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://www.feishu.cn/docx/{id}"));
    if let Ok(mut file) = fs::File::create_new(dir.join("飞书文档链接.txt")) {
        let _ = writeln!(file, "{url}");
    }
    let fill = || -> Result<()> {
        let anchors = check_cells(&fetch(dir, id, "with-ids")?, &r, false)?;
        for (index, (anchor, row)) in anchors.iter().zip(&r.rows).enumerate() {
            account.check_recipient()?;
            place(dir, id, anchor, row)
                .with_context(|| format!("第 {} 组「{}」配图未完成", index + 1, row.name))?;
            r.progress
                .store(index + 1, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(path) = &r.psd {
            account.check_recipient()?;
            attach(path, id).context("PSD 未能附加")?;
        }
        let content = fetch(dir, id, "with-ids")?;
        check_cells(&content, &r, true)?;
        ensure!(
            r.psd.is_none() || content.contains("<source"),
            "附件未能回读"
        );
        Ok(())
    };
    let message = match fill() {
        Ok(()) => format!("已按飞书模板创建文档，已核对 {} 组截图和层数", r.rows.len()),
        Err(err) => format!("文档已创建，请打开检查。{err:#}"),
    };
    Ok(Receipt {
        path: dir.into(),
        message,
        report: None,
        url: Some(url),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLE: &str = r#"<root><title>标题</title><ul><li>对应项目需求汇总表：</li><li>画好分层说明的图绘：</li><li>期望回收时间：</li></ul><h2>固定要求</h2><img src="keep"/><cite doc-id="keep"/><table><thead><tr><th>序号</th><th>拆分说明截图</th><th>部位</th><th>层数</th><th>备注</th></tr></thead><tbody><tr><td>占位行</td></tr></tbody></table><p>末尾说明</p></root>"#;

    fn report() -> Report {
        let rows = (0..19)
            .map(|i| document::Row {
                path: format!("{i}.png").into(),
                width: 100,
                height: 100,
                name: format!("部件 {i}"),
                count: 2,
                note: "<&> 遮挡".into(),
            })
            .collect();
        Report {
            account: None,
            file: "example.docx".into(),
            title: "A & B <草稿>".into(),
            link: "https://example.org/?a=1&b=2".into(),
            deadline: String::new(),
            psd: None,
            rows,
            progress: Default::default(),
        }
    }
    #[test]
    fn publish_refuses_reports_without_a_verified_account() {
        let Err(e) = publish(report()) else {
            panic!("unexpected cloud write")
        };
        assert!(e.to_string().contains("请先登录飞书并授权"));
    }
    #[test]
    fn linked_template_replaces_only_intake_title_and_group_table() {
        let report = report();
        let xml = populate(EXAMPLE, &report).unwrap();
        assert!(xml.contains("固定要求") && xml.contains("末尾说明") && !xml.contains("占位行"));
        assert!(xml.contains("A &amp; B &lt;草稿&gt;") && xml.contains("?a=1&amp;b=2"));
        assert!(xml.contains(r#"<img src="keep"/><cite doc-id="keep"/>"#));
        assert_eq!(xml.matches("待补").count(), 2);
        assert_eq!(xml.matches("<tr>").count(), 20);
        let returned = format!("<root>{xml}</root>").replace("<p>图 ", r#"<p id="cell">图 "#);
        assert_eq!(check_cells(&returned, &report, false).unwrap().len(), 19);
        assert!(check_cells(&returned, &report, true).is_err());
        let changed = returned.replace("部件 3", "其他层");
        assert!(check_cells(&changed, &report, false).is_err());
        assert!(populate(&EXAMPLE.replace("备注", "其他"), &report).is_err());
        assert!(populate(&EXAMPLE.replace("期望回收时间", "回收"), &report).is_err());
    }
}
