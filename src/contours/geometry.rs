//! Build a replacement off-document. Preview and apply use identical geometry.
use anyhow::{Context, Result, ensure};
use kurbo::{BezPath, PathEl, Shape};
use layerink::{
    markup::Mark,
    model::{Doc, Layer, Line, P, parse_d},
};
use linesweeper::{BinaryOp, FillRule, binary_op};
use std::{collections::HashSet, sync::Arc};

pub(super) fn source(doc: &Doc, id: u64) -> Result<&Layer> {
    let layer = doc.get(id)?;
    layer.editable()?;
    ensure!(
        layer.mark == Mark::Stroke && !layer.lines.is_empty(),
        "请选中有线条的彩线图层"
    );
    Ok(layer)
}

#[derive(Clone)]
pub(super) struct Plan {
    pub from: Vec<u64>,
    pub to: Vec<Layer>,
    pub open: usize,
}

impl Plan {
    pub fn apply(self, doc: &Doc) -> Result<Doc> {
        let main = self.from[0];
        for id in &self.from {
            source(doc, *id)?;
        }
        let mut next = doc.clone();
        let remove: HashSet<_> = self.from.into_iter().filter(|id| *id != main).collect();
        next.layers.retain(|l| !remove.contains(&l.id));
        let at = next.index(main).context("主层不存在")?;
        next.active = self.to[0].id;
        if self.to.len() > 1 {
            next.next += self.to.len() as u64;
        }
        next.layers.splice(at..=at, self.to);
        Ok(next)
    }
}

fn path(raw: &str, close: bool) -> Result<(BezPath, bool)> {
    let mut bez = BezPath::from_svg(raw).context("路径格式有误")?;
    let els = bez.elements();
    ensure!(
        els.len() >= 3
            && els.len() <= 16384
            && els.iter().skip(1).all(|e| !matches!(e, PathEl::MoveTo(_))),
        "每条轮廓需要一条连续路径"
    );
    ensure!(
        els[..els.len() - 1]
            .iter()
            .all(|e| !matches!(e, PathEl::ClosePath)),
        "闭合后不能续画"
    );
    let open = !matches!(els.last(), Some(PathEl::ClosePath));
    ensure!(!open || close, "建议中的每个轮廓都须以 Z 闭合");
    if open {
        bez.close_path();
    }
    ensure!(
        bez.is_finite() && bez.area().abs() > 0.0001,
        "轮廓没有有效面积"
    );
    Ok((bez, open))
}

// A layer can contain several independently wound strokes. Union each solid
// separately, so reversed winding and nested detail lines never punch holes.
pub(super) fn merge(doc: &Doc, ids: &[u64]) -> Result<Plan> {
    ensure!(!ids.is_empty(), "请选择主层");
    let mut target = source(doc, ids[0])?.clone();
    let mut open = 0;
    let mut curves = vec![];
    for &id in ids {
        let layer = source(doc, id)?;
        for line in layer.lines.iter() {
            let (bez, gap) = path(&line.path(), true)
                .with_context(|| format!("「{}」不能围成外轮廓", layer.name))?;
            open += usize::from(gap);
            curves.push(bez);
        }
    }
    ensure!(curves.len() > 1 || open > 0, "请勾选其他部件");
    // Balanced reduction avoids repeatedly sweeping the whole accumulated path.
    let mut lines = std::panic::catch_unwind(move || -> Result<Vec<Line>> {
        while curves.len() > 1 {
            let mut pairs = curves.into_iter();
            curves = vec![];
            while let Some(a) = pairs.next() {
                let Some(b) = pairs.next() else {
                    curves.push(a);
                    break;
                };
                let union = binary_op(&a, &b, FillRule::NonZero, BinaryOp::Union)?;
                let mut merged = BezPath::new();
                for contour in union.into_contours().filter(|c| c.parent.is_none()) {
                    merged.extend(contour.path);
                }
                ensure!(!merged.is_empty(), "没有可用的外轮廓");
                curves.push(merged);
            }
        }
        let mut lines = vec![];
        // Keep one raw SVG d per loop; a compound d would lose control points
        // when read by older versions of LayerInk.
        let mut part = BezPath::new();
        for el in curves.pop().context("没有可合并的轮廓")? {
            part.push(el);
            if matches!(el, PathEl::ClosePath) {
                lines.extend(parse_d(&part.to_svg(), 1., P::ZERO)?);
                part = BezPath::new();
            }
        }
        ensure!(part.is_empty() && !lines.is_empty(), "无法生成闭合轮廓");
        Ok(lines)
    })
    .map_err(|_| anyhow::anyhow!("轮廓求交失败，请检查节点位置"))??;
    lines.sort_by_key(|line| std::cmp::Reverse(line.points.len()));
    target.lines = Arc::new(lines);
    Ok(Plan {
        from: ids.to_vec(),
        to: vec![target],
        open,
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Child {
    name: String,
    d: String,
}

pub(super) fn refine(doc: &Doc, id: u64, parts: &serde_json::Value) -> Result<Plan> {
    let base = source(doc, id)?;
    let items = parts.as_array().context("需要 parts 数组")?;
    ensure!(
        (2..=32).contains(&items.len()),
        "拆细建议需要 2 到 32 个子部件"
    );
    let mut to = vec![];
    let mut names = HashSet::new();
    let mut paths = HashSet::new();
    let bounds = base.bounds();
    let allowed = bounds.expand((bounds.size().max_elem() * 0.25).max(4.));
    let colors = [
        0x00ddef, 0xff4776, 0xffb11f, 0x9065ff, 0x35e289, 0x368aff, 0xff62ed,
    ];
    for (i, value) in items.iter().enumerate() {
        let Child { name, d } =
            serde_json::from_value(value.clone()).context("每项都需要 name 和 d")?;
        let name = name.trim();
        ensure!(
            (1..=64).contains(&name.chars().count())
                && !name.chars().any(char::is_control)
                && names.insert(name.to_owned()),
            "子部件名称须有效且不重复"
        );
        ensure!(d.len() <= 65536, "子部件路径过长");
        let (bez, _) = path(&d, false)?;
        ensure!(paths.insert(bez.to_svg()), "子部件轮廓重复");
        let lines = parse_d(&d, 1., P::ZERO)?;
        ensure!(
            lines.len() == 1 && lines[0].points.len() >= 4,
            "请为每个子部件提供一个闭合轮廓"
        );
        let mut layer = Layer::new(
            doc.next + i as u64,
            &base.group,
            name,
            colors[i % colors.len()],
            base.width,
        );
        layer.lines = Arc::new(lines);
        ensure!(
            bounds.intersects(layer.bounds()) && allowed.contains_rect(layer.bounds()),
            "「{name}」超出所选部件，请使用原图坐标"
        );
        to.push(layer);
    }
    Ok(Plan {
        from: vec![id],
        to,
        open: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(paths: &[&str]) -> Doc {
        let mut doc = Doc::default();
        for raw in paths {
            let id = doc.add("组", "层", 0x412672, 2.);
            doc.edit(id).unwrap().lines = Arc::new(parse_d(raw, 1., P::ZERO).unwrap());
        }
        doc
    }

    #[test]
    fn joined_and_disjoint_loops_keep_their_own_closed_paths() {
        let doc = fixture(&[
            "M10 10 H30 V30 H10 Z",
            "M30 10 H50 V30 H30 Z",
            "M80 10 Q100 0 120 10 V30 H80 Z",
        ]);
        let plan = merge(&doc, &[1, 2, 3]).unwrap();
        assert_eq!(plan.to[0].lines.len(), 2);
        assert!(!plan.to[0].hit(P::new(30., 20.), 0.1));
        assert!(!plan.to[0].hit(P::new(65., 10.), 0.1));
        assert!(plan.to[0].lines.iter().all(|s| s.path().ends_with('Z')));
        assert!(
            plan.to[0]
                .lines
                .iter()
                .any(|s| s.path().contains(['C', 'Q']))
        );
    }

    #[test]
    fn inner_voids_are_not_kept_as_contours() {
        let doc = fixture(&[
            "M0 0 H30 V10 H0 Z",
            "M0 20 H30 V30 H0 Z",
            "M0 10 H10 V20 H0 Z",
            "M20 10 H30 V20 H20 Z",
        ]);
        let plan = merge(&doc, &[1, 2, 3, 4]).unwrap();
        assert_eq!(plan.to[0].lines.len(), 1);
        assert!(!plan.to[0].hit(P::new(10., 15.), 1.));
        assert!(plan.to[0].hit(P::new(0., 15.), 1.));
    }

    #[test]
    fn closed_or_open_paths_must_have_area_and_be_editable() {
        let mut doc = fixture(&["M0 10 H30 V30 H0", "M0 20 L30 20", "M0 10 H60 V30 Z"]);
        let plan = merge(&doc, &[1]).unwrap();
        assert_eq!(plan.open, 1);
        assert!(plan.to[0].lines[0].path().ends_with('Z'));
        assert!(merge(&doc, &[1, 2]).is_err());
        doc.edit(3).unwrap().visible = false;
        assert!(merge(&doc, &[1, 3]).is_err());
        doc.edit(1).unwrap().locked = true;
        assert!(plan.apply(&doc).is_err());
        assert_eq!(doc.layers.len(), 3);
    }
}
