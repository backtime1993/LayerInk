"""本机层绘接口。只依赖 Python 标准库和同目录的层绘助手。"""
from contextlib import contextmanager
from pathlib import Path
import base64
import json
import subprocess
import tempfile

_ROOT = Path(__file__).resolve().parent
_BIN = _ROOT / "层绘助手.exe"
if not _BIN.is_file():
    _BIN = _ROOT / "target" / "release" / "agent.exe"

def _call(*args, request=None):
    with tempfile.TemporaryDirectory(prefix="layerink-") as temp:
        argv = [str(_BIN), *map(str, args)]
        if request is not None:
            file = Path(temp) / "request.json"
            file.write_text(json.dumps(request, ensure_ascii=False, allow_nan=False), encoding="utf-8")
            argv.append(str(file))
        proc = subprocess.run(argv, capture_output=True, encoding="utf-8",
                              creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), timeout=45)
        text = proc.stdout if proc.stdout else proc.stderr
        try:
            result = json.loads(text)
        except ValueError:
            raise RuntimeError(text[:600] or "层绘助手未响应") from None
        if proc.returncode or isinstance(result, dict) and "error" in result:
            raise RuntimeError(result.get("error", text))
        return result

def sessions():
    return _call("sessions")

def inspect(source, layer_id=None):
    return _call("inspect", source, *([] if layer_id is None else [layer_id]))

def create(source, destination):
    return _call("init", source, destination)

def apply(source, destination, ops):
    """离线新建一个编辑结果，拒绝覆盖已有目标。"""
    return _call("apply", source, destination, request={"ops": list(ops)})

def export(source, destination):
    return _call("render", source, destination)

class Session:
    def __init__(self, session_id):
        self.key = session_id
        self.rev = None
        self.refresh()

    def _send(self, action, **kwargs):
        data = _call("live", self.key, request=dict(action=action, rev=self.rev, **kwargs))
        self.rev = data["rev"]
        return data

    def refresh(self):
        self.state = self._send("inspect")
        self.layers = self.state["layers"]
        return self.state

    def find(self, name, group=None):
        hits = [l for l in self.layers if l["name"] == name and (not group or l["group"] == group)]
        if len(hits) != 1:
            raise LookupError(f"{name} 匹配到 {len(hits)} 层，请指定分组或编号")
        return hits[0]["id"]

    def artwork(self, destination):
        """导出当前版本的纯底图预览，最长边 1600 像素，拒绝覆盖。"""
        data = base64.b64decode(self._send("artwork")["png"], validate=True)
        path = Path(destination)
        with path.open("xb") as out:
            out.write(data)
        return path

    def propose(self, parts):
        """提交分组和名称供用户勾选，不直接写入图层或保存。"""
        return self._send("propose", parts=list(parts))

    def refine(self, layer_id, parts):
        """Stage closed child paths for user review, without editing the document."""
        return self._send("refine", id=layer_id, parts=list(parts))

    def paths(self, layer_id):
        v = _call("live", self.key, request={"action": "inspect", "detail": True, "id": layer_id})
        if v["rev"] != self.rev:
            raise RuntimeError("工程已更改，请刷新后再编辑")
        return v["layers"][0]["paths"]

    @contextmanager
    def draft(self):
        """同一批变更只记一次撤销。如版本变化直接报错，不自动重试。"""
        ops = []
        yield ops
        if ops:
            self._send("apply", ops=ops)
            self.refresh()

    def pick(self, layer_id):
        """定位图层并聚焦显示，保留画布的缩放和位置。"""
        return self._send("pick", id=layer_id)

    def unpin(self):
        """解除聚焦，保留当前编辑目标。"""
        return self._send("unpin")

    def focus(self, layer_id):
        return self._send("focus", id=layer_id)

    def undo(self):
        self._send("undo")
        return self.refresh()

    def redo(self):
        self._send("redo")
        return self.refresh()

    def save(self):
        self._send("save")
        return self.refresh()
