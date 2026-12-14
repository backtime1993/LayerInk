# 从彩线路径到可编辑工程

## 新图

使用 Windows x64、Python 3.10 以上和 [LayerInk 公开版](https://github.com/backtime1993/LayerInk/releases/latest) 里的层绘助手。无需联网服务、图形窗口或额外 Python 库。如果只安装了 Skill，向脚本显式传入助手位置。不要从待处理的陌生素材目录自动运行程序。

对照每个部件的可见轮廓实际测量，编写 UTF-8 JSON。`size` 是原图尺寸，`parts` 从最前到最后，同组相邻、组内名称唯一。每项的 `d` 是 SVG 路径，`color` 用六位十六进制，`width` 是原图像素。下例只展示语法。

```json
{
  "size": [1200, 840],
  "parts": [
    {"group":"五官","name":"微笑","color":"#aa7cff","width":3,"d":"M484 429 Q505 454 536 417 Q560 454 588 428"},
    {"group":"耳朵","name":"画左耳内","color":"#ffe97a","width":4,"d":"M306 136 Q288 196 329 281 L415 224 Q362 159 306 136 Z"}
  ]
}
```

在解压后的发布目录用自带示例验证。为用户制图时换成实际原图、量好的路径和新的输出位置。

```powershell
python .\skills\layerink-split\scripts\annotate.py .\examples\fox.png .\examples\parts.json .\fox-check.svg --preview .\fox-check.png --helper .\层绘助手.exe
```

脚本适用 PNG、JPEG、WebP 原画。只清空从该图临时生成的空白模板，已有输出会被拒绝。内置示例应生成 25 个部件，微笑是有意开口的线。`review` 中的编号可用助手 `inspect 工程.svg 编号` 复核。检查原图尺寸、分件顺序与独立图层数后仍要看预览。

## 现有工程

- 保存修改前先用 `层绘助手.exe inspect 输入.svg` 读取组名、名称、编号、可见性和锁定。需要路径时最后追加编号。仅在确认目标未锁定后替换路径。文件夹中同名层必须按编号区分。
- 在可信的发布目录导入 `agent_sdk`，`ink.apply(source, new_svg, ops)` 可在新文件上局部修改。`op="replace"` 替换该层全部路径，`op="draw"` 追加笔画，`op="add"` 新建独立部件，`op="set"` 设置名称、颜色或可见性，`op="select"` 选择。多段路径可在第一段 replace 后逐段 draw。用 `ink.inspect(new_svg, layer_id)` 读回，`ink.export(new_svg, new_png)` 生成预览。保留其他图层的 ID、路径、顺序及显隐状态。
- 只有用户要求操作正在编辑的窗口时，才使用在线接口。用户在界面点 Agent 开启本机编辑。核对 `ink.sessions()` 的路径和未保存标记，使用准确的会话 ID。`s.pick(id)` 仅定位，`s.focus(id)` 还会缩放。将一批修改放进 `with s.draft() as ops`。遇到版本冲突或超时先读回，再决定是否重试。未经要求不调用 `s.save()`，它会一起保存窗口里用户自己的修改。
