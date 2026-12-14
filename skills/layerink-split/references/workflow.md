# 使用层绘助手

## 当前窗口优先用 MCP

1. 用 `layerink_sessions` 核对指定会话和文件名。用 `layerink_inspect` 读取原图尺寸、图层与版本。后续传同一 session 和 rev。
2. 亲自查看 `layerink_artwork` 返回的纯底图，按可见内容去重。只要建议时用 `layerink_propose` 提交 parts，每项仅含 group 和 name。等待用户勾选，无须保存。
3. 明确要求编辑时才用 `layerink_apply`。已有层指定 id，用原图像素坐标。更新 rev 后用 `layerink_inspect` 和 `layerink_preview` 核查结果。版本冲突时重新看图，超时先核实是否已生效。只读模式下不得绕过权限写入。

## 未配置 MCP 时的 Python 接口

从可信的层绘 0.2.5 或更新版目录导入 `agent_sdk`。按请求中的会话编号核对 `ink.sessions()` 的路径和未保存状态。不要默认选择第一个窗口。需要定位助手时，会话编号首段是进程 ID，可核对该进程所在目录。

```python
import agent_sdk as ink
s = ink.Session(session_id)
rev = s.rev
preview = s.artwork(new_png_path)
```

亲自打开该临时预览，按可见部件整理同组相邻、从前到后的名称对 `pairs`。与 `s.layers` 去重。最长边 1600 像素的预览仅供看图，描线用原图坐标。用后清理预览。

```python
if pairs and s.rev == rev:
    reply = s.propose([dict(group=g, name=n) for g, n in pairs])
    print(reply["suggested"])
```

每次 1 至 256 项，分组和名称各 1 至 64 字。返回待选数量。换图或版本变化须重新看图，超时先核对状态。用户确认后用 `s.refresh()` 检查新增层。仅在明确要求编辑时用 `s.draft()`，`draw` 追加、`replace` 替换，指定目标编号。不要自动保存。

## 生成彩线工程

用原画像素坐标，左上角为原点。按 [示例计划](https://github.com/backtime1993/LayerInk/blob/main/examples/parts.json) 准备 UTF-8 JSON，`size` 为宽高，`parts` 每项含 group、name、color、width、d。颜色用六位十六进制，d 为实测 SVG 路径，同组名称唯一。

在便携版目录运行，按任务替换原图、计划及输出路径。支持 PNG、JPEG、WebP 和有合成图的 PSD。输出须用新名称。

```powershell
python .\skills\layerink-split\scripts\annotate.py .\examples\fox.png .\examples\parts.json .\fox.svg --preview .\fox.png --helper .\层绘助手.exe
```

示例应为 25 层，微笑有意开口。已有工程用 `ink.inspect(src, id)` 查路径，再用 `ink.apply(src, new_svg, ops)` 另存。
