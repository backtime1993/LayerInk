# 层绘 · LayerInk

轻量的 Windows 彩线分层工具。一个部件一层，点线就能选中、修改或单独查看。

[下载 Windows x64 便携版](https://github.com/backtime1993/LayerInk/releases/latest/download/LayerInk-Windows-x64.zip)　·　[下载 Skill](https://github.com/backtime1993/LayerInk/releases/latest/download/layerink-split.zip)　·　[接入 MCP](Agent使用说明.md)

![层绘里的 25 层小狐狸示例](docs/preview.png)

## 从一张图开始

1. 拖入 PNG、JPEG、WebP 或 PSD。右侧从 **0 个部件** 开始，打开已有 SVG 会保留原分层。
2. 直接落笔，每笔建一层。也可以点「新建部件」，填写名称和分组，再按 B 在同一层续画。
3. 按 Ctrl + S 保存可编辑 SVG，按 Ctrl + E 导出可见内容为 PNG。再次保存会保留一份滚动回退。

## 让 Agent 建议部件

按[接入说明](Agent使用说明.md)配置随助手提供的 MCP。可选只读模式，无需另装服务。

点右侧「交给 Agent 按图建议」，把复制的请求发给已接入、能看图的 Agent。它会看当前原画，返回分组清单。勾选后才新增空层，已有线条不变。可一次撤销。

已有图层时，点图层栏的机器人图标进入。旧工程也可在这里清理仍与旧模板一致的空层。已画、改名、改样式、隐藏或锁定的层都会保留。

便携版已附 [layerink-split](skills/layerink-split/SKILL.md)。使用 Codex 时，把整个技能文件夹放到 `~/.codex/skills/` 并重启客户端。层绘不运行识别模型，也不会自动上传图片。右上角 Agent 默认关闭，开启后同一账户的本机程序可读取、编辑和保存当前工程。仅向可信程序开放。

## 编辑速查

| 想做什么 | 操作 |
| --- | --- |
| 选中部件 | 点彩线定位图层，重叠处按 Shift 点选轮换 |
| 画线 | N 新建，B 续画，E 擦除。出现闭合圆环时松手才补齐缺口 |
| 管理图层 | F2 改名或分组，眼睛切换显隐，右键删除 |
| 只看一层 | S 独显，G 聚焦，聚焦下拉菜单可调遮罩深浅 |
| 自由变换 | Ctrl + T，拖角缩放，框角外旋转，双击框内确认，Esc 取消 |
| 常用操作 | Ctrl + Z 撤销，Ctrl + Y 重做，空格拖动画布，F1 查看全部快捷键 |

**PSD** 仅读取合成图，原文件保持不变。缺少合成图时，请在 Photoshop 开启「最大兼容性」另存或导出 PNG。CMYK 和 HDR 的颜色为近似预览。

**分享前** 留意 SVG 内含原画和隐藏图层。给别人看马赛克或模糊效果时，请导出 PNG 并检查画面。

[标注工具](docs/annotations.png)　·　[自由变换](docs/transform.png)　·　[聚焦与弹窗](docs/dialogs.png)

## 开发与许可

Windows x64 需 Rust stable、MSVC 和 Windows SDK。在仓库根目录运行 `cargo test --release --locked` 和 `cargo build --release --locked`。

程序、Skill 和示例采用 [MIT](LICENSE) 许可。另见[第三方声明](THIRD_PARTY_NOTICES.txt)。
