"""Run with the official Python MCP SDK against a disposable LayerInk SVG.

Arguments: path to helper, PID of a --live-check app, its scratch SVG.
Never edit a real user document. Start both processes under an isolated LOCALAPPDATA.
"""
import asyncio
import base64
from contextlib import asynccontextmanager
import json
import os
from pathlib import Path
import struct
import subprocess
import sys

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


@asynccontextmanager
async def client(exe, *args):
    config = StdioServerParameters(command=str(exe), args=["mcp", *args],
                                   env={"LOCALAPPDATA": os.environ["LOCALAPPDATA"]})
    async with stdio_client(config) as (rx, tx), ClientSession(rx, tx) as s:
        server = await s.initialize()
        assert server.serverInfo.name == "layerink"
        await s.send_ping()
        yield s


async def call(s, name, failed=False, **args):
    out = await s.call_tool("layerink_" + name, args)
    assert bool(out.isError) == failed, str(out.content[0])[:300]
    if failed:
        return out.content[0].text
    meta = json.loads(out.content[0].text)
    assert "path" not in meta
    if name in {"artwork", "preview"}:
        assert "png" not in meta and out.content[1].mimeType == "image/png"
        png = base64.b64decode(out.content[1].data, validate=True)
        assert png[:8] == b"\x89PNG\r\n\x1a\n"
        assert max(struct.unpack(">II", png[16:24])) <= 1600
        return png
    return meta


async def main(exe, pid, scratch):
    root = Path(os.environ["LOCALAPPDATA"]).resolve()
    assert scratch.is_relative_to(root) and scratch.name == "mcp-scratch.svg"
    assert (root / "mcp-test-only").is_file()
    async with client(exe, "--read-only") as s:
        assert len((await s.list_tools()).tools) == 4
        for _ in range(40):
            found = (await call(s, "sessions"))["sessions"]
            if found:
                break
            await asyncio.sleep(0.1)
        assert len(found) == 1 and found[0]["pid"] == pid and found[0]["file"] == scratch.name
        key = found[0]["session"]
        state = await call(s, "inspect", session=key)
        assert not state["dirty"] and state["count"] > 0
        before = await call(s, "preview", session=key, rev=state["rev"])
        raw = await call(s, "artwork", session=key, rev=state["rev"])
        assert raw != before
    async with client(exe) as s:
        names = {t.name for t in (await s.list_tools()).tools}
        assert names == {"layerink_" + key for key in (
            "sessions", "inspect", "artwork", "preview", "propose", "refine",
            "apply", "view", "history", "save"
        )}
        async def run(name, **kw):
            return await call(s, name, session=key, **kw)
        rev = state["rev"]
        bad = [dict(op="add", name="bad"), dict(op="delete", id=999999)]
        await run("apply", rev=rev, ops=bad, failed=True)
        assert (await run("inspect"))["rev"] == rev
        edit = await run("apply", rev=rev, ops=[dict(op="add", name="测试彩线", group="MCP",
                          d="M60 60 L800 220", width=9, color="#ff1155")])
        assert edit["dirty"] and edit["count"] == state["count"] + 1
        layer = edit["active"]
        assert (await run("inspect", id=layer))["layers"][0]["paths"] == ["M60 60 L800 220"]
        await run("history", rev=rev, action="undo", failed=True)
        r = edit["rev"]
        assert (await run("view", rev=r, id=layer, action="focus"))["pinned"] == layer
        assert (await run("view", rev=r, action="unpin"))["pinned"] is None
        assert (await run("preview", rev=r)) != before
        assert (await run("artwork", rev=r)) == raw
        undo = await run("history", rev=r, action="undo")
        assert not undo["dirty"] and (await run("preview", rev=undo["rev"])) == before
        redo = await run("history", rev=undo["rev"], action="redo")
        r = redo["rev"]
        await run("save", rev=r, confirm=False, failed=True)
        assert not (await run("save", rev=r, confirm=True))["dirty"]
        disk = json.loads(subprocess.check_output([exe, "inspect", scratch]))
        assert disk["count"] == edit["count"] and any(x["name"] == "测试彩线" for x in disk["layers"])
        # A split preview must not accept open paths or mutate the original.
        await run("refine", rev=r, id=layer, failed=True, parts=[
            dict(name="左", d="M60 60 L430 60 L430 140"),
            dict(name="右", d="M430 140 H800 V220 H430 Z"),
        ])
        assert not (await run("inspect"))["pending_refine"]
        suggestion = await run("propose", rev=r, parts=[dict(group="测试", name="星形徽章")])
        assert suggestion["suggested"] == 1 and suggestion["pending_suggestions"]
        after = await run("inspect")
        assert after["rev"] == r and not after["dirty"] and after["count"] == edit["count"]
        print("MCP SDK: all 10 tools, read-only, atomic error, images, stale revision, save and review OK")


if __name__ == "__main__":
    asyncio.run(main(Path(sys.argv[1]).resolve(), int(sys.argv[2]), Path(sys.argv[3]).resolve()))
