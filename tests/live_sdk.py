"""Use a scratch SVG instance, pass the PID set up by the test runner."""
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import agent_sdk as sdk

for attempt in range(50):
    match = [i for i in sdk.sessions() if i['pid'] == int(sys.argv[1])]
    if match:
        break
    time.sleep(.08)
assert len(match)==1 and Path(match[0]["path"]).resolve() == Path(sys.argv[2]).resolve()
s = sdk.Session(match[0]["session"])
count=len(s.layers)
assert not s.state['dirty'] and count>=12
i=s.find("围巾飘带","衣饰")
curve = s.paths(i)
with s.draft() as ops:
    ops.extend([dict(op="add",name="新部件",group="前发",d="M100 100L500 500"),dict(op="set",id=i,visible=False)])
assert s.state["dirty"] and len(s.layers)==count+1
s.undo()
assert not s.state["dirty"] and s.paths(i)==curve
s.redo()
s.save()
assert not s.state["dirty"]
assert len(sdk.inspect(sys.argv[2])["layers"]) == count+1
rev = s.rev
review = s.refine(s.find("新部件", "前发"), [
    dict(name="上半", d="M100 100 H300 V300 H100 Z"),
    dict(name="下半", d="M300 300 H500 V500 H300 Z"),
])
assert review["suggested"] == 2 and review["pending_refine"]
assert not s.refresh()["dirty"] and s.rev == rev and len(s.layers) == count + 1
print("Live SDK: inspect, batch, undo, redo, save, reopen and split preview OK")
