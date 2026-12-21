use anyhow::{Context, Result, ensure};
use layerink::agent::{live, sessions};
use serde_json::{Value as V, json};
use std::path::Path;

fn tool(name: &str, desc: &str, properties: V, required: &[&str], read_only: bool) -> V {
    json!({
        "name":format!("layerink_{name}"),"description":desc,
        "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
        "annotations":{"readOnlyHint":read_only,"openWorldHint":false}
    })
}

pub fn catalog(read_only: bool) -> Vec<V> {
    let session = json!({"type":"string","pattern":"^[0-9]+-[0-9]+$","description":"从 layerink_sessions 核对的窗口编号"});
    let number = json!({"type":"integer","minimum":1});
    let target = json!({"session":session,"rev":number});
    let both = &["session", "rev"];
    let mut list = vec![
        tool(
            "sessions",
            "列出已开启 Agent 的层绘窗口。核对文件名、会话号和未保存状态，不自动选择。",
            json!({}),
            &[],
            true,
        ),
        tool(
            "inspect",
            "读取当前版本 rev、原图尺寸、图层及聚焦状态。指定 id 只返回该层及 SVG 路径。",
            json!({"session":session,"id":number}),
            &["session"],
            true,
        ),
        tool(
            "artwork",
            "读取纯底图 PNG，最长边 1600 像素。由当前 Agent 自己看图，禁止启动本地模型。",
            target.clone(),
            both,
            true,
        ),
        tool(
            "preview",
            "读取当前可见图层的合成 PNG 预览，最长边 1600 像素，不保存。",
            target.clone(),
            both,
            true,
        ),
    ];
    if read_only {
        return list;
    }
    let field = json!({"type":"string","minLength":1,"maxLength":64});
    let mut propose = target.clone();
    propose["parts"] = json!({"type":"array","minItems":1,"maxItems":256,"items":{
        "type":"object","properties":{"group":field,"name":field},
        "required":["group","name"],"additionalProperties":false
    }});
    list.push(tool(
        "propose",
        "看过当前底图后提交分组和部件名供用户勾选。仅建议时到此停止。返回 suggested 是候选数量。",
        propose,
        &["session", "rev", "parts"],
        false,
    ));

    let mut refine = target.clone();
    refine["id"] = number.clone();
    refine["parts"] = json!({"type":"array","minItems":2,"maxItems":32,"items":{
        "type":"object","properties":{"name":field,"d":{"type":"string","minLength":1,"maxLength":65536}},
        "required":["name","d"],"additionalProperties":false
    }});
    list.push(tool("refine","按底图与指定图层 paths 提交拆细预览。每个子部件提供名称、原图坐标的独立闭合 SVG 路径。仅供预览，由用户确认替换，不调用 apply 或保存。",refine,&["session","rev","id","parts"],false));

    let mut apply = target.clone();
    let string = json!({"type":"string"});
    let float = json!({"type":"number"});
    let boolean = json!({"type":"boolean"});
    apply["ops"] = json!({"type":"array","minItems":1,"maxItems":4096,"items":{
        "type":"object","properties":{
            "op":{"type":"string","enum":["add","set","draw","replace","erase","move","select","delete","background"]},
            "id":number,"group":string,"name":string,"color":{"type":"string","pattern":"^#[a-fA-F0-9]{6}$"},
            "width":{"type":"number","minimum":0.1,"maximum":400},
            "visible":boolean,"locked":boolean,"dx":float,"dy":float,"radius":float,
            "d":{"type":"string","description":"原图像素坐标的 SVG 路径"},
            "points":{"type":"array","minItems":1,"items":{"type":"array","minItems":2,"maxItems":2,"items":float}}
        },"required":["op"],"additionalProperties":false
    }});
    list.push(tool("apply","仅在用户要求直接修改时使用。每批一次撤销。add 需 name，可带 d 或 points，background 需 visible，其他操作需 id。draw 追加，replace 替换，erase 需 points 和 radius。原图坐标从左上起算。",apply,&["session","rev","ops"],false));

    let mut view = target.clone();
    view["action"] = json!({"type":"string","enum":["pick","focus","unpin"]});
    view["id"] = number;
    list.push(tool(
        "view",
        "pick 定位，focus 定位并放大，两者需 id。unpin 解除聚焦。",
        view,
        &["session", "rev", "action"],
        false,
    ));
    let mut history = target.clone();
    history["action"] = json!({"type":"string","enum":["undo","redo"]});
    list.push(tool(
        "history",
        "撤销或重做当前窗口最近的一整批操作。可能包含用户改动，先核对。",
        history,
        &["session", "rev", "action"],
        false,
    ));
    let mut save = target;
    save["confirm"] = json!({"type":"boolean","enum":[true]});
    list.push(tool(
        "save",
        "用户明确要求保存时才传 confirm=true。保存已绑定的 SVG，包括用户尚未保存的改动。",
        save,
        &["session", "rev", "confirm"],
        false,
    ));
    list
}

// Never forward arbitrary arguments as a live action, even if the client ignores the schema.
fn request(name: &str, schema: &V, args: &V) -> Result<V> {
    let obj = args.as_object().context("参数必须是对象")?;
    for k in obj.keys() {
        ensure!(schema["properties"].get(k).is_some(), "存在未知参数 {k}");
    }
    for k in schema["required"].as_array().unwrap() {
        ensure!(obj.contains_key(k.as_str().unwrap()), "缺少参数 {k}");
    }
    for k in ["rev", "id"] {
        if let Some(n) = obj.get(k) {
            ensure!(n.as_u64().is_some_and(|i| i > 0), "{k} 必须是正整数");
        }
    }
    let mut req = json!({"rev":args["rev"]});
    let action = match name {
        "layerink_sessions" => return Ok(V::Null),
        "layerink_inspect" => {
            if let Some(id) = obj.get("id") {
                req["id"] = id.clone();
                req["detail"] = json!(true);
            }
            "inspect"
        }
        "layerink_artwork" => "artwork",
        "layerink_preview" => "preview",
        "layerink_propose" => {
            req["parts"] = args["parts"].clone();
            "propose"
        }
        "layerink_refine" => {
            req["id"] = args["id"].clone();
            req["parts"] = args["parts"].clone();
            "refine"
        }
        "layerink_apply" => {
            let ops = args["ops"].as_array().context("ops 必须为数组")?;
            ensure!((1..=4096).contains(&ops.len()), "请提供 1 到 4096 个操作");
            for op in ops {
                if !matches!(op["op"].as_str(), Some("add" | "background")) {
                    ensure!(
                        op["id"].as_u64().is_some_and(|n| n > 0),
                        "修改已有图层必须传入目标 id"
                    );
                }
            }
            req["ops"] = args["ops"].clone();
            "apply"
        }
        "layerink_view" | "layerink_history" => {
            let action = &args["action"];
            ensure!(
                schema["properties"]["action"]["enum"]
                    .as_array()
                    .unwrap()
                    .contains(action),
                "不支持此动作"
            );
            if action == "pick" || action == "focus" {
                req["id"] = obj.get("id").context("请指定目标图层 id")?.clone();
            }
            action.as_str().unwrap()
        }
        "layerink_save" => {
            ensure!(args["confirm"] == true, "请先确认保存所有改动");
            "save"
        }
        _ => anyhow::bail!("未知工具"),
    };
    req["action"] = json!(action);
    Ok(req)
}

fn reduce_path(value: &mut V) {
    if let Some(path) = value.as_object_mut().and_then(|s| s.remove("path")) {
        value["file"] = json!(
            path.as_str()
                .and_then(|s| Path::new(s).file_name())
                .and_then(|s| s.to_str())
        );
    }
}

pub fn call(name: &str, schema: &V, args: &V) -> Result<Vec<V>> {
    let req = request(name, schema, args)?;
    let mut data = if req.is_null() {
        let mut list = sessions();
        for v in &mut list {
            reduce_path(v);
        }
        json!({"sessions":list})
    } else {
        let key = args["session"].as_str().context("请指定会话编号")?;
        let mut info = live(key, &req)?;
        if let Some(e) = info["error"].as_str() {
            anyhow::bail!("{e}，请重新 inspect 核对后再操作");
        }
        reduce_path(&mut info);
        info["session"] = json!(key);
        if req["action"] == "inspect" && args.get("id").is_some() {
            ensure!(
                info["layers"]
                    .as_array()
                    .is_some_and(|list| list.len() == 1),
                "图层不存在"
            );
        }
        info
    };
    let png = data.as_object_mut().and_then(|s| s.remove("png"));
    let mut content = vec![json!({"type":"text","text":serde_json::to_string(&data)?})];
    if let Some(image) = png {
        content.push(json!({"type":"image","mimeType":"image/png","data":image}));
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted_calls() {
        let tools = catalog(false);
        let req = |name: &str, args: V| {
            let t = tools.iter().find(|t| t["name"] == name).unwrap();
            request(name, &t["inputSchema"], &args)
        };
        assert!(
            req(
                "layerink_apply",
                json!({"session":"1-1","rev":1,"ops":[{"op":"delete"}]})
            )
            .is_err()
        );
        assert!(
            req(
                "layerink_view",
                json!({"session":"1-1","rev":1,"action":"save"})
            )
            .is_err()
        );
        assert!(
            req(
                "layerink_save",
                json!({"session":"1-1","rev":1,"confirm":false})
            )
            .is_err()
        );
        assert!(req("layerink_propose", json!({"session":"1-1","parts":[]})).is_err());
        assert!(
            req(
                "layerink_history",
                json!({"session":"1-1","rev":1,"action":"undo"})
            )
            .is_ok()
        );
        let args = json!({"session":"1-1","rev":3,"id":5,"parts":[
            {"name":"上","d":"M1 1 H8 V10 Z"},{"name":"下","d":"M1 1 L8 10 H1 Z"}]});
        let proposal = req("layerink_refine", args.clone()).unwrap();
        assert_eq!(proposal["action"], "refine");
        assert_eq!(proposal["parts"], args["parts"]);
        assert_eq!(proposal["id"], 5);
        assert!(!catalog(true).iter().any(|t| t["name"] == "layerink_refine"));
        assert!(
            req(
                "layerink_refine",
                json!({"session":"1-1","rev":1,"parts":[]})
            )
            .is_err()
        );
        let mut d = json!({"path":"temp/private/project.svg"});
        reduce_path(&mut d);
        assert_eq!(d, json!({"file":"project.svg"}));
    }
}
