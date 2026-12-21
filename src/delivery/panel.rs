use super::*;
use crate::{dialogs::*, style::*};
use egui::*;

use feishu::Access;

pub enum Panel {
    Options(Box<Form>, Access),
    Busy(Task),
    Finished(Box<Receipt>),
    Failed(String),
}

fn start(
    c: &egui::Context,
    progress: Option<Progress>,
    job: impl FnOnce() -> Result<Receipt> + Send + 'static,
) -> Panel {
    let (tx, rx) = mpsc::channel();
    let ctx = c.clone();
    std::thread::spawn(move || {
        let _ = tx.send(job());
        ctx.request_repaint();
    });
    Panel::Busy(Task { rx, progress })
}

fn option(ui: &mut Ui, r: Rect, id: &str, title: &str, checked: &mut bool) {
    let response = ui
        .interact(r, Id::new(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        *checked = !*checked;
    }
    crate::ui::tree::checkbox(ui.painter(), pos2(r.left() + 10., r.center().y), *checked);
    label(
        ui.painter(),
        r.left() + 26.,
        r.center().y,
        title,
        15.,
        if response.hovered() { ACC } else { INK },
    );
}

fn account_row(ui: &mut Ui, access: &mut Access, template: &str) {
    access.poll(ui.ctx(), template);
    let r = row(ui, 40.);
    let y = r.center().y;
    label(ui.painter(), r.left(), y, "飞书账号", 14., SUB);
    let green = Color32::from_rgb(25, 133, 96);
    let (text, color) = match access {
        Access::Ready(a, _) if a.template.is_empty() => {
            (format!("{}  ·  已登录，请设置模板", a.name), SUB)
        }
        Access::Ready(a, _) => (format!("{}  ·  已登录并授权", a.name), green),
        Access::Idle | Access::Waiting(_, _, false) => ("正在验证登录和模板权限…".to_owned(), SUB),
        Access::Waiting(_, _, true) => ("请在浏览器用本人账号完成授权…".to_owned(), ACC),
        Access::NotInstalled => ("请先安装并配置飞书 CLI".to_owned(), DANGER),
        Access::Blocked(reason) => (reason.clone(), DANGER),
    };
    let area = rect(r.left() + 91., r.top(), r.width() - 299., r.height());
    ui.painter()
        .circle_filled(pos2(area.left() + 5., y), 4., color);
    let font = FontId::proportional(14.);
    let line = ui
        .painter()
        .layout(text.clone(), font.clone(), color, f32::INFINITY);
    if line.size().x > area.width() - 18. {
        let mut job = text::LayoutJob::simple_singleline(text.clone(), font, color);
        job.wrap.max_rows = 1;
        job.wrap.max_width = area.width() - 18.;
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(
            pos2(area.left() + 15., y - galley.size().y / 2.),
            galley,
            color,
        );
    } else {
        label(ui.painter(), area.left() + 15., y, &text, 14., color);
    }
    ui.interact(area, Id::new("feishu-account"), Sense::hover())
        .on_hover_text(text);
    let waiting = matches!(access, Access::Waiting(..));
    if action(
        ui,
        "check-account",
        rect(r.right() - 197., y - 15., 90., 30.),
        "重新检查",
        Tone::Quiet,
        !waiting,
    )
    .clicked()
        && !waiting
    {
        access.start(ui.ctx(), false, template);
    }
    let login = if access.account().is_some() {
        "切换账号"
    } else {
        "登录并授权"
    };
    if matches!(access, Access::NotInstalled) {
        ui.put(
            rect(r.right() - 106., y - 15., 106., 30.),
            Hyperlink::from_label_and_url("安装指南 ↗", "https://github.com/larksuite/cli"),
        );
    } else if action(
        ui,
        "login-account",
        rect(r.right() - 102., y - 15., 102., 30.),
        login,
        Tone::Secondary,
        !waiting,
    )
    .clicked()
        && !waiting
    {
        access.start(ui.ctx(), true, template);
    }
}

fn input(ui: &mut Ui, area: Rect, id: Id, value: &mut String, hint: &str, size: f32) -> Response {
    bg(ui.painter(), area, W, 9);
    let mut content = region(ui, area.shrink2(vec2(8., 1.)));
    let response = TextEdit::singleline(value)
        .frame(false)
        .margin(Margin::ZERO)
        .id(id)
        .font(FontId::proportional(size))
        .hint_text(RichText::new(hint).color(Color32::from_rgb(148, 151, 169)))
        .vertical_align(Align::Center)
        .desired_width(area.width() - 16.)
        .min_size(area.size() - vec2(16., 2.))
        .show(&mut content)
        .response;
    outline(ui, area, response.has_focus(), false);
    response
}

fn field(ui: &mut Ui, label_text: &str, value: &mut String, hint: &str) {
    let b = row(ui, 40.);
    label(ui.painter(), b.left(), b.center().y, label_text, 14., SUB);
    let area = rect(b.left() + 91., b.top() + 3., b.width() - 91., 33.);
    input(
        ui,
        area,
        Id::new(("export-input", label_text)),
        value,
        hint,
        15.,
    );
}
fn template_row(ui: &mut Ui, template: &mut feishu::Template, access: &mut Access) {
    let b = row(ui, 40.);
    label(ui.painter(), b.left(), b.center().y, "拆分模板", 14., SUB);
    let area = rect(b.left() + 91., b.top() + 3., b.width() - 207., 33.);
    let res = input(
        ui,
        area,
        Id::new("template-url"),
        &mut template.draft,
        "粘贴飞书 /docx/ 链接，保存到本机",
        14.,
    );
    if res.changed() {
        template.error = None;
    }
    let save = rect(b.right() - 104., b.top() + 3., 104., 33.);
    let enabled = template.changed() && !matches!(access, Access::Waiting(_, _, true));
    if enabled {
        let title = if template.draft.trim().is_empty() {
            "清除模板"
        } else {
            "保存模板"
        };
        if action(ui, "save-template", save, title, Tone::Secondary, true).clicked()
            && template.save()
        {
            *access = Access::Idle;
        }
    } else {
        center(
            ui.painter(),
            save,
            if template.saved.is_empty() {
                "仅存本机"
            } else {
                "本机已保存"
            },
            14.,
            SUB,
        );
    }
    if let Some(reason) = &template.error {
        outline(ui, area, res.has_focus(), true);
        ui.colored_label(DANGER, reason);
    }
}

fn open_local(path: &Path) -> Result<()> {
    ensure!(path.exists(), "本地文件已移动");
    let mut command = std::process::Command::new("explorer.exe");
    command.arg(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command.spawn()?;
    Ok(())
}

impl Form {
    fn options(&mut self, ui: &mut Ui, editor: &Editor, access: &mut Access) -> bool {
        let b = row(ui, 38.);
        let w = (b.width() - 16.) / 3.;
        for (i, (kind, key, name)) in [
            (Kind::Canvas, "canvas-export", "当前画布 PNG"),
            (Kind::Groups, "group-export", "分组 PNG"),
            (Kind::Report, "doc-export", "飞书拆分说明"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(b.left() + i as f32 * (w + 8.), b.top(), w, b.height());
            let tone = if self.kind == kind {
                Tone::Primary
            } else {
                Tone::Secondary
            };
            if action(ui, key, r, name, tone, true).clicked() {
                if self.kind != kind && !matches!(access, Access::Waiting(..)) {
                    *access = Access::Idle;
                }
                self.kind = kind;
            }
        }
        ui.add_space(12.);
        let options = row(ui, 24.);
        option(
            ui,
            rect(options.left(), options.top(), 200., 24.),
            "skip-hidden",
            "不导出隐藏的图层彩线",
            &mut self.skip_hidden,
        );
        if self.kind != Kind::Canvas {
            option(
                ui,
                rect(options.left() + 210., options.top(), 109., 24.),
                "group-bg",
                "叠加原画",
                &mut self.background,
            );
        }
        if self.kind == Kind::Report && !self.template.saved.is_empty() {
            ui.put(
                rect(options.right() - 128., options.top(), 128., 24.),
                Hyperlink::from_label_and_url("查看飞书模板 ↗", &self.template.saved),
            );
        }
        ui.add_space(10.);
        let list = if self.kind == Kind::Canvas {
            Vec::new()
        } else {
            groups(&editor.h.doc, self.skip_hidden)
        };
        let total: usize = list.iter().map(|g| g.layers.len()).sum();
        let info = if self.kind == Kind::Canvas {
            let art = &editor.art;
            let tip = if self.skip_hidden {
                "按当前显隐和独显状态合成"
            } else {
                "包含所有彩线，忽略临时独显"
            };
            format!("{} × {} px    ·    {tip}", art.w, art.h)
        } else if list.is_empty() {
            "没有可导出的彩线。请检查图层显隐或取消勾选。".to_owned()
        } else {
            let action = if self.kind == Kind::Report {
                "每组一行，截图按部件范围裁切"
            } else {
                "每组一张原尺寸合成图，忽略临时独显"
            };
            format!("{} 组    ·    {total} 层彩线    ·    {action}", list.len())
        };
        let tip = row(ui, 35.);
        bg(ui.painter(), tip, TINT, 8);
        label(
            ui.painter(),
            tip.left() + 12.,
            tip.center().y,
            &info,
            14.,
            ACC,
        );
        if self.kind == Kind::Canvas {
            return true;
        }
        ui.add_space(10.);
        if self.kind == Kind::Report {
            account_row(ui, access, &self.template.saved);
            template_row(ui, &mut self.template, access);
            field(
                ui,
                "文档标题",
                &mut self.title,
                "项目名 | 拆分需求表 - 图绘名.PSD",
            );
            field(
                ui,
                "需求汇总表",
                &mut self.link,
                "项目云文档链接，留空标为待补",
            );
            field(
                ui,
                "期望回收",
                &mut self.deadline,
                "填写日期或时间，留空标为待补",
            );
            let psd = row(ui, 36.);
            label(
                ui.painter(),
                psd.left(),
                psd.center().y,
                "图绘 PSD",
                14.,
                SUB,
            );
            let button = rect(psd.left() + 91., psd.top() + 2., 118., 32.);
            if action(ui, "pick-psd", button, "选择文件", Tone::Secondary, true).clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .add_filter("PSD", &["psd"])
                    .pick_file()
            {
                self.psd = Some(p);
            }
            let name = self
                .psd
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("未选择，先生成草稿");
            let area = rect(
                button.right() + 10.,
                psd.top(),
                psd.width() - 285.,
                psd.height(),
            );
            label(
                &ui.painter_at(area),
                area.left(),
                psd.center().y,
                name,
                14.,
                MUTED,
            );
            if self.psd.is_some()
                && action(
                    ui,
                    "clear-psd",
                    rect(psd.right() - 62., psd.top() + 2., 62., 32.),
                    "移除",
                    Tone::Quiet,
                    true,
                )
                .clicked()
            {
                self.psd = None;
            }
            ui.add_space(6.);
        }
        let header = row(ui, 26.);
        let p = ui.painter();
        label(p, header.left() + 8., header.center().y, "部位", 14., SUB);
        label(p, header.left() + 158., header.center().y, "层数", 14., SUB);
        label(
            p,
            header.left() + 220.,
            header.center().y,
            if self.kind == Kind::Report {
                "备注 · 可编辑"
            } else {
                "导出文件"
            },
            14.,
            SUB,
        );
        let max_height = if self.kind == Kind::Report {
            (ui.ctx().screen_rect().height() - 638.).clamp(32., 180.)
        } else {
            245.
        };
        ScrollArea::vertical()
            .id_salt("export-groups")
            .max_height(max_height)
            .auto_shrink([false, true])
            .show_rows(ui, 36., list.len(), |ui, range| {
                for i in range {
                    let g = &list[i];
                    let b = row(ui, 36.);
                    let m = b.center().y;
                    if i % 2 == 0 {
                        bg(ui.painter(), b, BG, 5);
                    }
                    let col = rect(b.left() + 8., b.top(), 144., 36.);
                    label(&ui.painter_at(col), col.left(), m, g.name, 14., INK);
                    label(
                        ui.painter(),
                        b.left() + 164.,
                        m,
                        &g.layers.len().to_string(),
                        14.,
                        INK,
                    );
                    let rest = rect(b.left() + 218., b.top() + 3., b.width() - 232., 30.);
                    if self.kind == Kind::Report {
                        let mut value = self
                            .notes
                            .get(&g.key)
                            .cloned()
                            .unwrap_or_else(|| g.detail());
                        let res = input(
                            ui,
                            rest,
                            Id::new(("export-note", g.key)),
                            &mut value,
                            "填写备注",
                            14.,
                        );
                        if res.changed() {
                            self.notes.insert(g.key, value.clone());
                        }
                        res.on_hover_text(value);
                    } else {
                        label(
                            &ui.painter_at(rest),
                            rest.left(),
                            m,
                            &format!("{:02}-{}.png", i + 1, safe_name(g.name)),
                            14.,
                            INK,
                        );
                    }
                }
            });
        if self.kind == Kind::Report {
            let link = self.link.trim();
            if !link.is_empty() && !(link.starts_with("http://") || link.starts_with("https://")) {
                ui.colored_label(DANGER, "请填写以 https:// 或 http:// 开头的项目链接");
                return false;
            }
            if self.title.trim().is_empty() {
                return false;
            }
        }
        !list.is_empty()
    }

    fn choose(&self, e: &Editor, local: bool) -> Result<Option<Job>> {
        let dest = if self.kind == Kind::Canvas {
            let Some(mut path) = rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name("彩线分层.png")
                .save_file()
            else {
                return Ok(None);
            };
            path.set_extension("png");
            ensure!(
                path != e.source
                    && !(path.exists() && path.canonicalize().ok() == e.source.canonicalize().ok()),
                "请使用不同文件名"
            );
            path
        } else if self.kind == Kind::Report && !local {
            let cache = layerink::project::path_root().join("拆分说明");
            fs::create_dir_all(&cache)?;
            cache
        } else {
            let Some(dir) = rfd::FileDialog::new()
                .set_title("选择保存目录，将自动新建子文件夹")
                .pick_folder()
            else {
                return Ok(None);
            };
            dir
        };
        let stem = e
            .source
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        Ok(Some(Job {
            art: e.art.clone(),
            doc: if self.kind == Kind::Canvas {
                canvas(&e.h.doc, e.show_lines, e.solo, self.skip_hidden)
            } else {
                e.h.doc.clone()
            },
            form: self.clone(),
            stem,
            destination: dest,
        }))
    }
}

impl Panel {
    #[cfg(test)]
    pub fn skips_hidden(&self) -> bool {
        matches!(self,Self::Options(f,_) if f.skip_hidden)
    }
    pub fn checking(&self) -> bool {
        matches!(self,Self::Options(f,Access::Idle | Access::Waiting(..)) if f.kind == Kind::Report)
    }
    pub fn preview(editor: &Editor) -> Self {
        let mut form = Form::new(editor);
        form.kind =
            if std::env::args().any(|a| matches!(a.as_str(), "--qa-groups" | "--export=groups")) {
                Kind::Groups
            } else {
                Kind::Report
            };
        Self::Options(Box::new(form), Access::Idle)
    }
}
impl Editor {
    pub fn export_ui(&mut self, _: &egui::Context) {
        if !self.dialog() {
            self.delivery = Some(Panel::Options(Box::new(Form::new(self)), Access::Idle));
        }
    }
    pub fn delivery_dialog(&mut self, c: &egui::Context) {
        let Some(mut state) = self.delivery.take() else {
            return;
        };
        if let Panel::Busy(task) = &state {
            match task.rx.try_recv() {
                Ok(Ok(result)) => state = Panel::Finished(Box::new(result)),
                Ok(Err(err)) => state = Panel::Failed(format!("{err:#}")),
                Err(mpsc::TryRecvError::Disconnected) => {
                    state = Panel::Failed("导出任务中断".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    c.request_repaint_after(std::time::Duration::from_millis(120));
                }
            }
        }
        let mut cancel = false;
        let mut next = None;
        let busy = matches!(state, Panel::Busy(_));
        let title = match &state {
            Panel::Options(..) => "导出",
            Panel::Busy(_) => "正在导出",
            Panel::Finished(r) if r.report.is_some() => "核对拆分说明",
            Panel::Finished(_) => "导出完成",
            Panel::Failed(_) => "导出未完成",
        };
        let resp=modal("export",self.shade).show(c,|ui|{
            if let Panel::Busy(task)=&state{
                ui.set_width(410.);
                if let Some((current,count))=&task.progress{
                    let n=current.load(std::sync::atomic::Ordering::Relaxed);
                    let text=if n==*count {"正在回读飞书文档并核对截图".into()}else{format!("按飞书模板写入配图    {n} / {count}")};
                    ui.horizontal(|ui|{ui.spinner();ui.label(text);});
                    ui.add_space(12.);
                    ui.add(ProgressBar::new(n as f32/ *count as f32).fill(ACC));
                }else{
                    ui.horizontal(|ui|{ui.spinner();ui.label("正在生成文件，请稍候…");});
                }
                return;
            }
            cancel=head(ui,&self.icons,&mut self.shade,616.,"export",title);
            match &mut state{
                Panel::Options(form,access)=>{
                    let ready=form.options(ui,self,access);
                    let r=footer(ui);
                    let primary=match form.kind{
                        Kind::Canvas=>"导出 PNG",
                        Kind::Groups=>"一键导出",
                        Kind::Report=>"核对并创建",
                    };
                    let report=form.kind==Kind::Report;
                    let local=report && action(ui,"export-local",rect(r.left(),r.top(),116.,42.),"另存本地",Tone::Secondary,ready).clicked() && ready;
                    if !report {
                        let hint=if form.kind==Kind::Groups{"新建文件夹，不覆盖同名导出"}else{"按原图尺寸保存"};
                        label(ui.painter(),r.left(),r.center().y,hint,14.,MUTED);
                    }
                    let account=access.verified_for(&form.template).cloned();
                    let (go,back)=buttons(ui,r,primary,ready && (!report || account.is_some()));
                    cancel|=back;
                    if go||local{
                        match form.choose(self,local){
                            Ok(Some(job))=>next=Some(start(c,None,move||{
                                if report && !local {
                                    account.as_ref().ok_or_else(||anyhow::anyhow!("请先验证飞书账号"))?.recheck()?;
                                }
                                let mut receipt=job.run()?;
                                if local {
                                    receipt.report=None;
                                } else if let Some(report)=&mut receipt.report {
                                    report.account=account;
                                }
                                Ok(receipt)
                            })),
                            Err(err)=>next=Some(Panel::Failed(err.to_string())),
                            Ok(None)=>{}
                        }
                    }
                }
                Panel::Finished(receipt)=>{
                    ui.label(RichText::new(&receipt.message).size(16.).color(INK));
                    ui.add_space(12.);
                    if let Some(report)=&receipt.report{
                        ui.label(RichText::new(&report.title).size(17.).color(ACC));
                        ui.add_space(8.);
                        if let Some(account)=&report.account{
                            ui.label(RichText::new(format!("飞书账号    {}",account.name)).color(INK).size(16.));
                            ui.hyperlink_to("打开飞书原模板 ↗",&account.template);
                        }
                        ui.add_space(8.);
                        ui.label("确认后读取上方模板，在当前账号的云空间根目录创建新文档，填入各组彩线截图和备注，不自动分享。Word 仅供本地核对。");
                        if let Some(file)=&report.psd{ui.label(format!("以下 PSD 会作为附件上传到文末\n{}",file.display()));}
                        else{ui.label("未选择 PSD，文档会标为待补。");}
                    }else if let Some(url)=&receipt.url{
                        ui.hyperlink_to("打开飞书文档",url.as_str());
                    }
                    ui.add_space(10.);
                    ui.label(RichText::new(receipt.path.display().to_string()).size(14.).color(MUTED));
                    let r=footer(ui);
                    let folder=if receipt.path.is_dir(){&receipt.path}else{receipt.path.parent().unwrap_or(&receipt.path)};
                    if action(ui,"open-folder",rect(r.left(),r.top(),110.,42.),"打开目录",Tone::Secondary,true).clicked()
                        && let Err(err)=open_local(folder) {
                        self.note(err.to_string());
                    }
                    let secondary=rect(r.left()+120.,r.top(),132.,42.);
                    if let Some(report)=&receipt.report {
                        if action(ui,"view-report",secondary,"查看 Word",Tone::Secondary,true).clicked()
                            && let Err(err)=open_local(&report.file) {
                            self.note(err.to_string());
                        }
                        let (go,back)=buttons(ui,r,"创建飞书文档",report.account.is_some());
                        cancel|=back;
                        if go{
                            let request=report.clone();
                            next=Some(start(c,Some((request.progress.clone(),request.rows.len())),move||feishu::publish(request)));
                        }
                    }else{
                        if let Some(url)=&receipt.url && action(ui,"copy-url",secondary,"复制链接",Tone::Secondary,true).clicked(){
                            c.copy_text(url.clone());
                        }
                        cancel|=action(ui,"export-close",rect(r.right()-108.,r.top(),108.,42.),"完成",Tone::Primary,true).clicked();
                    }
                }
                Panel::Failed(err)=>{
                    ui.label(RichText::new(&*err).color(DANGER));
                    let r=footer(ui);
                    cancel|=action(ui,"export-close",rect(r.right()-100.,r.top(),100.,42.),"关闭",Tone::Secondary,true).clicked();
                }
                Panel::Busy(_)=>{}
            }
        });
        if busy || !(cancel || resp.should_close()) {
            self.delivery = Some(next.unwrap_or(state));
        }
    }
}
