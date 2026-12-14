use crate::{model::*, project::*};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value as V, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Op {
    op: String,
    id: Option<u64>,
    name: Option<String>,
    group: Option<String>,
    color: Option<String>,
    width: Option<f32>,
    visible: Option<bool>,
    locked: Option<bool>,
    d: Option<String>,
    points: Option<Vec<[f32; 2]>>,
    radius: Option<f32>,
    dx: Option<f32>,
    dy: Option<f32>,
}
fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 240 && !s.chars().any(char::is_control)
}
pub fn apply(d: &Doc, v: &V) -> Result<Doc> {
    let ops: Vec<Op> = serde_json::from_value(v["ops"].clone())?;
    ensure!(
        !ops.is_empty() && ops.len() <= 4096,
        "请提供 1 到 4096 个操作"
    );
    let mut out = d.clone();
    for o in ops {
        for s in [&o.name, &o.group].into_iter().flatten() {
            ensure!(valid_text(s), "名称不能为空或过长")
        }
        let c = o.color.as_deref().map(parse_color).transpose()?;
        if let Some(w) = o.width {
            ensure!((0.1..=400.).contains(&w), "线宽无效")
        }
        let mut id = o.id.unwrap_or(out.active);
        match o.op.as_str() {
            "add" => {
                id = out.add(
                    o.group.as_deref().unwrap_or("新分件"),
                    o.name.as_deref().context("缺少 name")?,
                    c.unwrap_or(PAL[(out.next as usize) % 9]),
                    o.width.unwrap_or(4.),
                );
            }
            "delete" => {
                out.remove(id)?;
                continue;
            }
            "select" => {
                out.get(id)?;
                out.active = id;
                continue;
            }
            "background" => {
                out.bg = o.visible.context("缺少 visible")?;
                continue;
            }
            "set" | "draw" | "replace" | "erase" | "move" => {}
            _ => bail!("不支持 {}", o.op),
        }
        let l = out.edit(id)?;
        if let Some(true) = o.locked {
            ensure!(o.op == "set" || o.op == "add", "请单独锁定")
        }
        if o.locked == Some(false) {
            l.locked = false
        }
        if let Some(b) = o.visible {
            l.visible = b
        }
        if l.locked {
            ensure!(
                o.op == "set"
                    && o.name.is_none()
                    && o.group.is_none()
                    && c.is_none()
                    && o.width.is_none()
                    && o.d.is_none()
                    && o.points.is_none(),
                "图层已锁定"
            );
            continue;
        }
        if let Some(n) = o.name {
            l.name = n
        }
        if let Some(g) = o.group {
            l.group = g
        }
        if let Some(c) = c {
            l.color = c
        }
        if let Some(w) = o.width {
            l.width = w
        }
        let points = o
            .points
            .map(|v| v.into_iter().map(P::from).collect::<Vec<_>>());
        if let Some(p) = &points {
            ensure!(
                !p.is_empty()
                    && p.iter()
                        .all(|p| p.is_finite() && p.x.abs() < 1e7 && p.y.abs() < 1e7),
                "坐标无效"
            )
        }
        match o.op.as_str() {
            "add" | "replace" | "draw" => {
                if o.op != "add" {
                    l.editable()?;
                    ensure!(o.d.is_some() || points.is_some(), "请提供 d 或 points")
                }
                ensure!(
                    o.op != "draw" || !l.mark.filled(),
                    "实心标注请使用 replace 整体替换"
                );
                ensure!(!(o.d.is_some() && points.is_some()), "坐标与路径二选一");
                if o.op == "replace" {
                    l.mark = Default::default();
                    l.lines = Arc::default()
                }
                if let Some(s) = o.d {
                    Arc::make_mut(&mut l.lines).extend(parse_d(&s, 1., P::ZERO)?)
                }
                if let Some(pts) = points {
                    Arc::make_mut(&mut l.lines).push(Line::new(pts))
                }
            }
            "erase" => {
                l.editable()?;
                ensure!(!l.mark.filled(), "实心标注请整层删除");
                let p = points.context("缺少擦除坐标")?;
                let r = o.radius.context("缺少半径")?;
                ensure!((0.1..=1000.).contains(&r) && p.len() < 8000, "擦除参数超限");
                l.erase(p[0], r);
                for v in p.windows(2) {
                    l.sweep(v[0], v[1], r);
                }
            }
            "move" => {
                l.editable()?;
                let delta = egui::vec2(o.dx.unwrap_or(0.), o.dy.unwrap_or(0.));
                ensure!(delta.length() < 100000., "移动范围错误");
                l.mark.map(|p| p + delta);
                for q in Arc::make_mut(&mut l.lines) {
                    q.raw = None;
                    for p in &mut q.points {
                        *p += delta
                    }
                }
            }
            "set" => ensure!(
                o.d.is_none() && points.is_none(),
                "请用 draw 或 replace 变更路径"
            ),
            _ => unreachable!(),
        }
        if let Some(b) = o.locked {
            l.locked = b
        }
    }
    let mut groups = vec![];
    for l in &out.layers {
        if !groups.contains(&l.group) {
            groups.push(l.group.clone())
        }
    }
    out.layers
        .sort_by_cached_key(|l| groups.iter().position(|g| g == &l.group).unwrap());
    Ok(out)
}
pub fn describe(d: &Doc, art: &Art, path: &Path, details: bool, only: Option<u64>) -> V {
    let layers=d.layers.iter().filter(|a|only.is_none()||only==Some(a.id)).map(|a|{
 let b=a.bounds();let mut val=json!({"id":a.id,"group":a.group,"name":a.name,"color":hex(a.color),"width":a.width,"visible":a.visible,"locked":a.locked,"mark":a.mark,"lines":a.lines.len(),"box":if b.is_finite(){Some([b.left(),b.top(),b.right(),b.bottom()])}else{None}});
 if details{val["paths"]=json!(a.lines.iter().map(Line::path).collect::<Vec<_>>())} val
 }).collect::<Vec<_>>();
    json!({"path":path,"size":[art.w,art.h],"count":d.layers.len(),"next":d.next,"active":d.active,"background":d.bg,"layers":layers})
}
pub fn tick() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}
pub fn dir() -> PathBuf {
    path_root().join("sessions")
}
pub fn read(p: &Path) -> Result<V> {
    ensure!(p.metadata()?.len() <= 16_000_000, "请求过大");
    Ok(serde_json::from_str(
        fs::read_to_string(p)?.trim_start_matches('\u{feff}'),
    )?)
}
pub fn put(p: &Path, v: &V) -> Result<()> {
    let tmp = p.with_extension("writing");
    fs::write(&tmp, serde_json::to_vec(v)?)?;
    fs::rename(tmp, p)?;
    Ok(())
}
pub struct Mail {
    pub rx: mpsc::Receiver<(PathBuf, V)>,
    pub folder: PathBuf,
    pub key: String,
}
impl Mail {
    pub fn open(ctx: egui::Context) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(8);
        let key = format!("{}-{}", std::process::id(), tick());
        let path = dir().join(&key);
        fs::create_dir_all(&path)?;
        let folder = path.clone();
        std::thread::spawn(move || {
            while let Ok(entries) = fs::read_dir(&path) {
                for e in entries.flatten() {
                    let file = e.path();
                    if file.extension().is_some_and(|x| x == "req")
                        && e.file_type().is_ok_and(|f| f.is_file())
                    {
                        let cmd = read(&file);
                        if fs::remove_file(&file).is_err() {
                            continue;
                        }
                        let reply = file.with_extension("reply");
                        match cmd {
                            Ok(v) => {
                                if tx.send((reply, v)).is_err() {
                                    return;
                                }
                                ctx.request_repaint();
                            }
                            Err(e) => {
                                let _ = put(&reply, &json!({"error":e.to_string()}));
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        Ok(Self { rx, folder, key })
    }
    pub fn publish(&self, p: &Path, h: &History) -> Result<()> {
        put(
            &self.folder.join("session.json"),
            &json!({"session":self.key,"path":p,"rev":h.rev,"dirty":h.dirty(),"count":h.doc.layers.len(),"pid":std::process::id()}),
        )
    }
}
impl Drop for Mail {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.folder.join("session.json"));
        let _ = fs::remove_dir(&self.folder);
    }
}
pub fn sessions() -> Vec<V> {
    let mut list = vec![];
    for e in fs::read_dir(dir()).into_iter().flatten().flatten() {
        if let Ok(s) = read(&e.path().join("session.json")) {
            let Some(pid) = s["pid"].as_u64() else {
                continue;
            };
            unsafe {
                use windows_sys::Win32::System::Threading::*;
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
                if !h.is_null() {
                    let mut code = 0;
                    let ok = GetExitCodeProcess(h, &mut code);
                    windows_sys::Win32::Foundation::CloseHandle(h);
                    if ok != 0 && code == 259 {
                        list.push(s)
                    }
                }
            }
        }
    }
    list
}
pub fn live(key: &str, v: &V) -> Result<V> {
    ensure!(
        key.chars().all(|c| c.is_ascii_digit() || c == '-')
            && sessions().iter().any(|s| s["session"] == key),
        "会话不存在或 Agent 已关闭"
    );
    let file = dir()
        .join(key)
        .join(format!("{}-{}.req", tick(), std::process::id()));
    let reply = file.with_extension("reply");
    put(&file, v)?;
    for _ in 0..250 {
        std::thread::sleep(Duration::from_millis(40));
        if reply.exists() {
            let s = fs::read_to_string(&reply)?;
            let _ = fs::remove_file(&reply);
            return Ok(serde_json::from_str(&s)?);
        }
    }
    let _ = fs::remove_file(file);
    bail!("编辑器没有及时响应，请重新读取状态，避免重复提交")
}
