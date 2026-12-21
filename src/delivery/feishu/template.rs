//! Each Windows user chooses a template. Do not serialize it into artwork or exports.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn path() -> PathBuf {
    layerink::project::path_root().join("feishu-template.txt")
}

pub(super) fn normalize(raw: &str) -> Result<String> {
    let msg = "请粘贴飞书 /docx/ 文档链接";
    let base = raw
        .trim()
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/');
    let (host, token) = base
        .strip_prefix("https://")
        .and_then(|url| url.split_once("/docx/"))
        .context(msg)?;
    let host = host.to_ascii_lowercase();
    ensure!(
        ["feishu.cn", "larksuite.com"]
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
            && host
                .split('.')
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            && !token.is_empty() && token.bytes().all(|b| b.is_ascii_alphanumeric()),
        msg
    );
    Ok(format!("https://{host}/docx/{token}"))
}

#[derive(Default, Clone)]
pub(crate) struct Template {
    pub draft: String,
    pub saved: String,
    pub error: Option<String>,
}

impl Template {
    pub fn load() -> Self {
        Self::read(&path())
    }
    fn read(path: &Path) -> Self {
        let draft = fs::read_to_string(path)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let saved = normalize(&draft).unwrap_or_default();
        Self {
            draft,
            saved,
            error: None,
        }
    }
    pub fn changed(&self) -> bool {
        self.draft.trim() != self.saved
    }
    pub fn save(&mut self) -> bool {
        if let Err(e) = self.write(&path()) {
            self.error = Some(e.to_string());
            return false;
        }
        true
    }
    fn write(&mut self, path: &Path) -> Result<()> {
        let url = if self.draft.trim().is_empty() {
            String::new()
        } else {
            normalize(&self.draft)?
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context("无法创建本地配置目录")?;
        }
        fs::write(path, &url).context("模板未保存，请检查本地写入权限")?;
        self.draft.clone_from(&url);
        self.saved = url;
        self.error = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_lookalike_domains_and_non_document_links() {
        for url in [
            "",
            "https://feishu.cn.example.org/docx/a",
            "https://example.org/@a.feishu.cn/docx/a",
            "https://a.feishu.cn/docx/../a",
            "https://a.feishu.cn/wiki/b",
            "http://a.feishu.cn/docx/a",
            "https://foo@a.feishu.cn/docx/a",
            "https://a.feishu.cn/docx/",
        ] {
            assert!(normalize(url).is_err(), "{url}");
        }
        assert_eq!(
            normalize(" https://sample.larksuite.com/docx/Ab3/?from=other#block ").unwrap(),
            "https://sample.larksuite.com/docx/Ab3"
        );
    }

    #[test]
    fn local_config_roundtrip_and_invalid_edit_do_not_leak_query_or_replace_valid_link() {
        let dir = std::env::temp_dir().join(format!("layerink-config-{}", std::process::id()));
        let file = dir.join("feishu-template.txt");
        let mut config = Template::read(&file);
        assert!(config.saved.is_empty());
        config.draft = "https://example.feishu.cn/docx/Ab3?from=share".into();
        config.write(&file).unwrap();
        assert!(!config.changed());
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "https://example.feishu.cn/docx/Ab3"
        );
        config.draft = "not a link".into();
        assert!(config.write(&file).is_err() && config.changed());
        assert_eq!(Template::read(&file).saved, config.saved);
        config.draft.clear();
        config.write(&file).unwrap();
        assert!(Template::read(&file).saved.is_empty());
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
