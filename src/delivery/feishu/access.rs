//! Only the local CLI holds credentials. A grant is valid for one app/user pair.
use super::*;
use std::time::{Duration, Instant};

const SCOPES: [&str; 4] = [
    "docx:document:readonly",
    "docx:document:create",
    "docx:document:write_only",
    "docs:document.media:upload",
];

#[derive(Clone)]
pub(crate) struct Account {
    app: String,
    id: String,
    pub name: String,
    // Snapshot the exact template that this user could read during verification.
    pub template: String,
}

fn parse(status: &Value) -> Result<Account> {
    let user = &status["identities"]["user"];
    ensure!(
        status["identity"] == "user"
            && status["verified"] == true
            && user["status"] == "ready"
            && user["verified"] == true
            && user["available"] == true
            && user["tokenStatus"] == "valid",
        "未登录或登录已失效，请使用本人账号授权"
    );
    let required = |v: &Value| {
        v.as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .context("无法识别飞书账号，请重新登录")
    };
    let name = required(&user["userName"])?;
    let scopes = user["scope"].as_str().unwrap_or_default();
    ensure!(
        SCOPES
            .iter()
            .all(|&s| scopes.split_whitespace().any(|x| x == s)),
        "{name} · 缺少云文档或素材上传权限"
    );
    Ok(Account {
        template: String::new(),
        name,
        id: required(&user["openId"])?,
        app: required(&status["appId"])?,
    })
}

fn auth(args: &[&str]) -> Result<Value> {
    let mut cmd = command()?;
    let output = cmd
        .arg("auth")
        .args(args)
        .arg("--json")
        .stdin(Stdio::null())
        .output()
        .context("无法启动飞书 CLI")?;
    ensure!(
        output.status.success(),
        "飞书验证失败，请检查 CLI 配置和登录"
    );
    let data: Value =
        serde_json::from_slice(&output.stdout).context("无法读取登录状态，请更新飞书 CLI")?;
    ensure!(data["ok"] != false, "飞书登录未完成，请重试");
    Ok(data)
}

fn verify() -> Result<Account> {
    parse(&auth(&["status", "--verify"])?)
}

impl Account {
    fn matches(&self, current: &Account) -> Result<()> {
        ensure!(
            self.id == current.id && self.app == current.app,
            "飞书账号已切换，请重新打开导出并核对账号"
        );
        Ok(())
    }

    // A long multi-image upload spans several CLI processes. Stop sending
    // files if the local account was changed while the job was running.
    pub fn check_recipient(&self) -> Result<()> {
        let state = auth(&["status"])?;
        ensure!(
            state["appId"] == self.app && state["identities"]["user"]["openId"] == self.id,
            "飞书账号已切换，已停止上传"
        );
        Ok(())
    }

    pub fn recheck(&self) -> Result<()> {
        self.matches(&verify()?)
    }
}

// Login is explicitly initiated by the person at this computer. The URL and
// device code are never written to LayerInk settings, projects, or logs.
fn login(ctx: &egui::Context) -> Result<String> {
    let data = auth(&["login", "--scope", &SCOPES.join(" "), "--no-wait"])?;
    let data = data.get("data").unwrap_or(&data);
    let url = data["verification_url"]
        .as_str()
        .filter(|s| {
            s.strip_prefix("https://")
                .and_then(|s| s.split_once('/'))
                .is_some_and(|(host, _)| {
                    host == "feishu.cn"
                        || host.ends_with(".feishu.cn")
                        || host == "larksuite.com"
                        || host.ends_with(".larksuite.com")
                })
        })
        .context("未取得飞书授权地址，请检查 CLI 配置")?;
    let code = data["device_code"]
        .as_str()
        .filter(|v| !v.is_empty())
        .context("未取得飞书授权码，请重试")?;
    ctx.open_url(egui::OpenUrl::new_tab(url));
    ctx.request_repaint();
    let result = auth(&["login", "--device-code", code]).context("登录未完成，请重试")?;
    let success = result.get("data").unwrap_or(&result);
    success["user_open_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .context("请点击「重新检查」核对登录账号")
}

fn check(ctx: &egui::Context, signing_in: bool, template: String) -> Result<Account> {
    let signed_id = signing_in.then(|| login(ctx)).transpose()?;
    let mut account = verify()?;
    ensure!(
        signed_id.is_none_or(|id| id == account.id),
        "授权账号与所选账号不同，请重新检查"
    );
    if template.is_empty() {
        return Ok(account);
    }
    let dir = env::temp_dir();
    let body = fetch(&dir, &template, "simple")
        .with_context(|| format!("{} · 无法读取模板，请检查访问权限或网络", account.name))?;
    table(&roxmltree::Document::parse(&body).context("无法解析飞书模板")?)?;
    account.template = template;
    Ok(account)
}

#[derive(Default)]
pub(crate) enum Access {
    #[default]
    Idle,
    Waiting(mpsc::Receiver<Result<Option<Account>>>, Instant, bool),
    NotInstalled,
    Blocked(String),
    Ready(Account, Instant),
}

impl Access {
    pub fn account(&self) -> Option<&Account> {
        match self {
            Self::Ready(account, at) if at.elapsed() < Duration::from_secs(120) => Some(account),
            _ => None,
        }
    }
    pub fn verified_for(&self, template: &Template) -> Option<&Account> {
        self.account().filter(|a| {
            !template.changed() && !a.template.is_empty() && a.template == template.saved
        })
    }
    pub fn start(&mut self, ctx: &egui::Context, signing_in: bool, template: &str) {
        if cfg!(test) {
            *self = Self::Blocked("未登录".into());
            return;
        }
        let template = template.to_owned();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        *self = Self::Waiting(rx, Instant::now(), signing_in);
        std::thread::spawn(move || {
            // PATH can contain network drives. Probe once per check, off the UI thread.
            let result = installed()
                .then(|| check(&ctx, signing_in, template))
                .transpose();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context, template: &str) {
        if matches!(self, Self::Idle)
            || (matches!(self, Self::Ready(..)) && self.account().is_none())
        {
            self.start(ctx, false, template);
        }
        if let Self::Waiting(rx, at, login) = self {
            match rx.try_recv() {
                Ok(Ok(Some(account))) => *self = Self::Ready(account, Instant::now()),
                Ok(Ok(None)) => *self = Self::NotInstalled,
                Ok(Err(err)) => *self = Self::Blocked(err.to_string()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    *self = Self::Blocked("验证中断，请重试".into())
                }
                Err(mpsc::TryRecvError::Empty)
                    if at.elapsed().as_secs() >= if *login { 300 } else { 20 } =>
                {
                    *self = Self::Blocked("验证超时，请重新检查".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200))
                }
            }
        }
        if matches!(self, Self::Ready(..)) {
            ctx.request_repaint_after(Duration::from_secs(120));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn valid() -> Value {
        json!({"identity":"user","appId":"test","verified":true,"identities":{"user":{
            "status":"ready","verified":true,"available":true,"tokenStatus":"valid",
            "userName":"示例","openId":"first","scope":SCOPES.join(" ")}}})
    }
    #[test]
    fn only_the_checked_template_can_be_published() {
        let mut a = parse(&valid()).unwrap();
        let mut t = Template::default();
        assert!(
            Access::Ready(a.clone(), Instant::now())
                .verified_for(&t)
                .is_none()
        );
        a.template = "https://example.feishu.cn/docx/A".into();
        let access = Access::Ready(a.clone(), Instant::now());
        t.draft = a.template.clone();
        t.saved = a.template;
        assert!(access.verified_for(&t).is_some());
        t.draft = "https://example.feishu.cn/docx/B".into();
        assert!(access.verified_for(&t).is_none());
        t.saved = t.draft.clone();
        assert!(access.verified_for(&t).is_none());
    }
    #[test]
    fn require_verified_person_and_all_document_scopes() {
        assert!(parse(&Value::Null).is_err());
        assert_eq!(parse(&valid()).unwrap().name, "示例");
        for (path, value) in [
            ("/identity", json!("bot")),
            ("/verified", json!(false)),
            ("/identities/user/verified", json!(false)),
            ("/identities/user/available", json!(false)),
            ("/identities/user/openId", json!("")),
            ("/identities/user/tokenStatus", json!("expired")),
        ] {
            let mut d = valid();
            *d.pointer_mut(path).unwrap() = value;
            assert!(parse(&d).is_err());
        }
        for skip in SCOPES {
            let mut d = valid();
            d["identities"]["user"]["scope"] = json!(
                SCOPES
                    .into_iter()
                    .filter(|s| *s != skip)
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            assert!(parse(&d).is_err());
        }
    }
    #[test]
    fn reject_same_display_name_with_a_different_identity_and_expired_checks() {
        let person = parse(&valid()).unwrap();
        let mut other = person.clone();
        other.id = "second".into();
        assert!(person.matches(&other).is_err());
        other = person.clone();
        other.app = "other_app".into();
        assert!(person.matches(&other).is_err());
        assert!(
            Access::Ready(person, Instant::now() - Duration::from_secs(125))
                .account()
                .is_none()
        );
        assert!(Access::Idle.account().is_none());
    }
}
