//! Export an immutable snapshot. No solo/visibility toggling in the editor.
mod document;
mod feishu;
mod panel;
#[cfg(test)]
mod tests;

use crate::editor::Editor;
use anyhow::{Context, Result, ensure};
use layerink::{
    markup::Mark,
    model::{Doc, Layer},
    project::{Art, export},
};
pub use panel::Panel;
use std::{
    collections::HashMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::mpsc,
};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Kind {
    Canvas,
    Groups,
    Report,
}

#[derive(Clone)]
pub(crate) struct Form {
    template: feishu::Template,
    kind: Kind,
    skip_hidden: bool,
    background: bool,
    title: String,
    link: String,
    deadline: String,
    psd: Option<PathBuf>,
    notes: HashMap<u64, String>,
}
impl Form {
    fn new(editor: &Editor) -> Self {
        let stem = editor
            .source
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        Self {
            kind: Kind::Canvas,
            template: feishu::Template::load(),
            skip_hidden: true,
            background: editor.h.doc.bg,
            title: format!("{} | 拆分需求表", stem),
            link: String::new(),
            deadline: String::new(),
            psd: None,
            notes: HashMap::new(),
        }
    }
}

struct Group {
    key: u64,
    name: String,
    layers: Vec<Layer>,
}
impl Group {
    fn detail(&self) -> String {
        self.layers
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>()
            .join("、")
    }
}

fn groups(doc: &Doc, skip_hidden: bool) -> Vec<Group> {
    doc.layers
        .chunk_by(|a, b| a.group == b.group)
        .filter_map(|run| {
            let layers = run
                .iter()
                .filter(|l| {
                    l.mark == Mark::Stroke && !l.lines.is_empty() && (l.visible || !skip_hidden)
                })
                .cloned()
                .map(|mut l| {
                    l.visible = true;
                    l
                })
                .collect::<Vec<_>>();
            if layers.is_empty() {
                return None;
            }
            let name = run[0].group.trim();
            Some(Group {
                key: run[0].id,
                name: if name.is_empty() {
                    "未分组".into()
                } else {
                    name.into()
                },
                layers,
            })
        })
        .collect()
}

fn canvas(doc: &Doc, show: bool, solo: Option<u64>, skip_hidden: bool) -> Doc {
    let mut d = doc.clone();
    for l in &mut d.layers {
        l.visible = if !skip_hidden && l.mark == Mark::Stroke {
            true
        } else {
            show && l.visible && solo.is_none_or(|id| id == l.id)
        };
    }
    d
}

fn safe_name(s: &str) -> String {
    let s: String = s
        .trim()
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim_end_matches([' ', '.']);
    if s.is_empty() {
        "未命名".into()
    } else {
        s.into()
    }
}

fn fresh_directory(parent: &Path, name: &str) -> Result<PathBuf> {
    for n in 0..10000 {
        let dest = parent.join(if n == 0 {
            name.to_owned()
        } else {
            format!("{name} ({n})")
        });
        match fs::create_dir(&dest) {
            Ok(()) => return Ok(dest),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    }
    anyhow::bail!("目录下同名文件过多")
}

#[derive(Clone)]
struct Report {
    account: Option<feishu::Account>,
    file: PathBuf,
    title: String,
    rows: Vec<document::Row>,
    link: String,
    deadline: String,
    progress: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    psd: Option<PathBuf>,
}
pub struct Receipt {
    path: PathBuf,
    message: String,
    report: Option<Report>,
    url: Option<String>,
}
type Progress = (std::sync::Arc<std::sync::atomic::AtomicUsize>, usize);
pub struct Task {
    rx: mpsc::Receiver<Result<Receipt>>,
    progress: Option<Progress>,
}

struct Job {
    art: Art,
    doc: Doc,
    form: Form,
    stem: String,
    destination: PathBuf,
}
impl Job {
    fn run(self) -> Result<Receipt> {
        let Self {
            art,
            doc,
            form,
            stem,
            destination,
        } = self;
        if form.kind == Kind::Canvas {
            export(&destination, &art, &doc)?;
            return Ok(Receipt {
                path: destination,
                message: "已导出当前画布".into(),
                report: None,
                url: None,
            });
        }
        let list = groups(&doc, form.skip_hidden);
        ensure!(!list.is_empty(), "没有符合条件的彩线图层");
        let report = form.kind == Kind::Report;
        let suffix = if report {
            "拆分说明"
        } else {
            "分组彩线"
        };
        let folder = fresh_directory(&destination, &format!("{}-{}", safe_name(&stem), suffix))?;
        let make = || -> Result<Receipt> {
            let mut rows = vec![];
            let mut total = 0;
            for (i, group) in list.iter().enumerate() {
                let filename = format!("{:02}-{}.png", i + 1, safe_name(&group.name));
                let path = folder.join(&filename);
                let single = Doc {
                    bg: form.background,
                    layers: group.layers.clone(),
                    ..Default::default()
                };
                total += group.layers.len();
                if report {
                    rows.push(document::screenshot(&art, &single, group, &form, &path)?);
                } else {
                    export(&path, &art, &single).with_context(|| format!("无法写入 {filename}"))?;
                }
            }
            let n = list.len();
            let mut done = Receipt {
                path: folder.clone(),
                message: format!("已导出 {n} 张 PNG，共 {total} 层彩线"),
                report: None,
                url: None,
            };
            if report {
                let file = folder.join("拆分需求表.docx");
                document::write(&file, &form, &rows)?;
                done.message = format!("已生成本地说明，含 {n} 组截图、{total} 层彩线");
                done.report = Some(Report {
                    account: None,
                    file,
                    title: form.title.clone(),
                    rows,
                    link: form.link.clone(),
                    deadline: form.deadline.clone(),
                    progress: Default::default(),
                    psd: form.psd.clone(),
                });
            }
            Ok(done)
        };
        make().with_context(|| format!("导出未完成，已生成的文件保留在 {}", folder.display()))
    }
}
