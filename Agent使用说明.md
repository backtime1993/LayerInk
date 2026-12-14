# 层绘 Agent 接口

在可信的便携版目录使用 Python 3.10 以上版本。保留同目录的层绘助手和 `agent_sdk.py`。点击右上角 Agent 可开关本机读写权限。

## 按图建议

1. 用 `ink.sessions()` 核对用户指定的会话、路径和未保存状态。
2. 接入的 Agent 亲自查看纯底图，按可见部件拟定分组和名称。禁止调用本地模型。
3. 用同一版本提交候选。用户勾选确认后才创建图层。只要建议时，不执行编辑或保存。

```python
import agent_sdk as ink

s = ink.Session(session_id)
preview = s.artwork(new_png_path)
# Agent 查看预览，整理出实际的 (分组, 名称) 列表 pairs
if pairs:
    result = s.propose([dict(group=g, name=n) for g, n in pairs])
    print(result["suggested"])
```

预览最长边 1600 像素，写入新路径。每次提交 1 至 256 项，每个字段最多 64 字。同组同名自动跳过。超时或版本变化先核对状态，避免重复提交。

## 编辑速查

| 用途 | 方法 |
| --- | --- |
| 查找 | `s.refresh()` 刷新，`s.find(name, group)` 查编号，`s.paths(id)` 读原图坐标 |
| 定位 | `s.pick(id)` 选层，`s.focus(id)` 放大，`s.unpin()` 解除聚焦 |
| 批量修改 | `with s.draft() as ops` 内追加操作，整批一次撤销。指定目标编号，保留锁定层 |
| 文件 | `ink.inspect(src)` 读取，`ink.create(src, svg)` 建工程，`ink.apply(src, svg, ops)` 另存修改，`ink.export(svg, png)` 导出 |

坐标从原画左上角起算。操作有 add、set、draw、replace、erase、move、delete、select、background。离线输出须用新路径。仅在用户明确要求时调用 `s.save()`，它会保存窗口内全部改动。
