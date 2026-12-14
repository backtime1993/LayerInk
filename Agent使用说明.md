# 层绘的本机 Agent 接口

公开版默认关闭在线接口。打开可信的工程并点击右上角 Agent 后即可连接当前窗口。切换工程需重新开启。离线处理不需要开启。层绘助手与 agent_sdk.py 放在一起。Python 只需标准库。用当前 Windows 账户执行，后台新作直接写到新路径。修改已打开工程前先核对窗口的 session、path、dirty、rev，确认实际目标。每一批变更只入一次撤销栈。用户可点窗口顶部 Agent 断开会话。

## 在已打开的工程修一层

先单独读取 sessions()，核对路径与状态，从返回值选出准确会话。用下面的方式读取图层与原始坐标。操作坐标均是原画像素，从左上角开始。

```python
import agent_sdk as ink

print(ink.sessions())
s = ink.Session(session_id)
part = s.find("围巾飘带", group="衣饰")
print(s.state["size"], s.paths(part))
```

下面是绘制示例。请按实际原画定位，示例坐标仅用于测试副本。一次提交请求只接受白名单动作。上下文执行中抛出异常时不提交。

```python
with s.draft() as ops:
    ops.append(dict(op="add", name="发梢测试", group="前发",
                    color="#ff45bf", width=3, d="M400 420 Q425 390 445 437 L400 420 Z"))
n = s.find("发梢测试", group="前发")
print(s.paths(n))
s.undo()
```

可调用 s.redo()、s.refresh()。用 s.pick(id) 选中并定位对应行，保留画布缩放和位置。s.focus(id) 还会放大到部件。s.unpin() 解除聚焦。三者都不写文件或新增撤销记录。下一帧用 s.refresh() 读取 pinned（当前聚焦层编号）、shade（遮罩强度，默认 0.75，未聚焦时为 null）、shade_lightness（灰色明暗，默认 0.5，0 为黑色、1 为白色）及 row_visible（选中行是否已滚入视野）。s.save() 将当前窗口的内容保存到其已绑定的原生工程，包含用户未保存的修改。原画和外部 SVG 请先另存为。检查保存后的路径、dirty 和需要修改的层，也可通过 ink.inspect(path, id) 从磁盘重新读回。

## 离线新作

```python
import agent_sdk as ink

doc = ink.inspect(source)
print(doc["size"], doc["layers"])
ink.apply(source, new_svg, [
    dict(op="add", group="前发", name="画左前发 01",
         color="#00ffdd", width=3, d="M80 35 C70 78 83 99 96 114 Q77 76 80 35 Z")
])
print(ink.inspect(new_svg))
ink.export(new_svg, new_png)
```

ink.create(底图, 新工程) 按默认分件模板创建。已有模板的空层，先按名字确认唯一编号，再用 replace 或 draw 填入。每个可独立运动的部件分配一个独立 ID，分组与命名参见 README。离线写入拒绝覆盖目标。

## 控制台

层绘助手支持 sessions、inspect SOURCE [ID]、init SOURCE NEW.svg、apply SOURCE NEW.svg REQUEST.json、render SOURCE NEW.png、live SESSION REQUEST.json。输出为 UTF-8 JSON，失败时检查退出码和 error。请求采用 UTF-8 文件。

- 读取已打开的工程可用 {"action":"inspect","id":1,"detail":true}。省略 id 列出全部。status 只读概要。
- 批量编辑可用 {"action":"apply","rev":1,"ops":[{"op":"set","id":1,"visible":false}]}。rev 必须使用刚读取的值。离线 apply 只需要 ops。
- 其余在线动作有 undo、redo、pick、unpin、focus、save，都需要 rev。pick 和 focus 还需要 id。
- add 接受 group、name、color、width、d 或 points。d 是 SVG 路径。points 是像素坐标对数组，闭合时首尾需重复。手画时的近距离闭合仅用于画布，接口写入时按原路径保留开口。add 后的活动层是该新层。
- set 修改 name、group、visible、locked、color、width。draw 追加路径，replace 替换当前层的路径，erase 接受 points 和 radius。move 接受 dx、dy。delete 删除，select 选择。background 用 visible 控制底图。除新增和底图外，建议都显式传 id。
- 当 transforming 为 true 时，界面正在预览自由变换，读取结果仍是变换前的已确认轮廓。此时暂停写入。版本冲突、用户正在画线或超时时，重新读取并核对操作实际结果，再决定是否重新提交。避免直接覆盖文件或重复操作。
