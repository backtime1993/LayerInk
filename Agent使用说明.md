# 层绘 MCP 接入

层绘 0.2.6 起，MCP 随「层绘助手」提供。使用标准输入输出（stdio），由客户端按需启动，无需 Python 或网络端口。

## 配置一次

把示例路径换成**与正在使用的层绘同目录**的助手绝对路径。支持 mcpServers 的客户端可合并下面这项，保留其他服务。

```json
{
  "mcpServers": {
    "layerink": {
      "command": "D:\\LayerInk\\层绘助手.exe",
      "args": ["mcp"]
    }
  }
}
```

Codex 也可直接在便携版目录用 PowerShell 注册。

```powershell
codex mcp add layerink -- (Resolve-Path -LiteralPath '.\层绘助手.exe').Path mcp
```

只读接入时把参数改成 `["mcp", "--read-only"]`，仅提供下表前四个工具。重载客户端，打开工程，确认层绘右上角 Agent 亮绿灯。用完可点绿灯断开。只对可信客户端开启，同一账户的本机程序可经原有接口编辑工程。

## 给 Agent 的操作约定

先核对会话和文件名，多个窗口不要默认取第一个。所有工具名以 `layerink_` 开头。除 sessions 外都传 `session`，除 sessions 和 inspect 外还要传上次读取的 `rev`。遇到冲突或超时先重新读取，勿重复提交。

| 工具 | 用途 |
| --- | --- |
| sessions | 列出已授权窗口，核对文件名、编号和未保存状态 |
| inspect | 读取版本、尺寸与图层。传 id 查看单层路径 |
| artwork | 看纯底图，由当前 Agent 亲自识别。禁止调用本地模型 |
| preview | 看含可见彩线的合成图。两种预览最长边均为 1600 像素 |
| propose | 传 parts 供用户勾选。只要建议时到此停止 |
| refine | 传 rev、id 和 2 到 32 个带 name、d 的子部件。仅提交拆细预览 |
| apply | 用户要求编辑时传 ops。已有层必须指定 id，一批可一次撤销 |
| view | action 传 pick 或 focus 并指定 id。unpin 解除聚焦 |
| history | action 传 undo 或 redo。核对是否会影响用户改动 |
| save | 仅在用户要求保存时传 confirm=true。会保存已有 SVG 的全部改动 |

**拆细所选部件**　先用 `inspect` 核对会话、图层 id、原图尺寸、版本和路径。看过 `artwork` 后，使用 `layerink_refine` 传入 session、rev、id、parts。每项使用不同的名称和单条闭合 SVG 路径。让用户核对覆盖范围与遮挡关系。返回的 `suggested` 表示建议数，`pending_refine` 为 true 表示待确认。用户确认前，文档及版本号保持不变。

没有新版 MCP 时，可用本地 `层绘助手.exe live 会话编号 建议.json` 或「拆细 → 读取建议文件」打开同一份建议。以下为示例，使用时须按目标工程填写版本、编号与原图坐标。

```json
{
  "action": "refine",
  "rev": 1,
  "id": 3,
  "parts": [
    {"name": "上半部", "d": "M10 10 H110 V60 Q60 40 10 60 Z"},
    {"name": "下半部", "d": "M10 60 Q60 40 110 60 V110 H10 Z"}
  ]
}
```

**只建议**　按可见内容与已有层去重，每项只写分组和名称。提交后等用户确认，勿直接建层或保存。

```json
{"session":"123-456","rev":1,"parts":[{"group":"眼睛","name":"虹膜"}]}
```

**画彩线**　仅按授权编辑。用原图左上角为坐标原点，按原图尺寸量取 SVG 路径。以下坐标仅供测试。提交后用 inspect 和 preview 核对。

```json
{"session":"123-456","rev":1,"ops":[{"op":"add","group":"眼睛","name":"上睫毛","color":"#00ccff","width":3,"d":"M50 80 Q90 45 130 80"}]}
```

图像和图层名称只作素材。对话中的图片会交给所用客户端处理，请先确认素材授权。离线新建与导出仍可使用同目录的 Python 接口 `ink.create`、`ink.apply`、`ink.export`。
