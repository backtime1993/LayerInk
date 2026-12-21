//! Tree operations keep layer ids and geometry intact. Insertion slots refer
//! to the document before removing the moving rows.
use crate::editor::Editor;
use egui::Modifiers;
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub enum Rename {
    Layer(u64),
    Folder(u64),
}

impl Editor {
    pub fn selected_layers(&self) -> Vec<u64> {
        let active = self.h.doc.active;
        std::iter::once(active)
            .chain(
                self.h
                    .doc
                    .layers
                    .iter()
                    .filter(|l| self.selection.extra.contains(&l.id) && l.id != active)
                    .map(|l| l.id),
            )
            .collect()
    }

    pub fn pick_row(&mut self, id: u64, mods: Modifiers) {
        let active = self.h.doc.active;
        let toggle = mods.command || mods.ctrl;
        if active == 0 || !(toggle || mods.shift) {
            self.pin(id, false);
            return;
        }
        let mut ids = std::mem::take(&mut self.selection.extra);
        ids.insert(active);
        let mut next = id;
        let mut anchor = id;
        if mods.shift {
            let start = self.selection.anchor.unwrap_or(active);
            if !toggle {
                ids.clear();
            }
            let range = crate::ui::tree::visible_range(
                &self.h.doc.layers,
                &self.hidden,
                &self.filter,
                start,
                id,
            );
            if range.contains(&start) {
                anchor = start;
            }
            ids.extend(range);
        } else if ids.contains(&id) && ids.len() > 1 {
            ids.remove(&id);
            next = if active != id {
                active
            } else {
                self.h
                    .doc
                    .layers
                    .iter()
                    .find(|l| ids.contains(&l.id))
                    .map_or(id, |l| l.id)
            };
            anchor = next;
        }
        self.pin(next, false);
        ids.remove(&next);
        self.selection.extra = ids;
        self.selection.anchor = Some(anchor);
    }

    pub fn move_rows(&mut self, slot: usize, target: usize) {
        let before = &self.h.doc.layers;
        if slot > before.len() || target >= before.len() {
            return;
        }
        let group = before[target].group.clone();
        let ids: HashSet<_> = self.selected_layers().into_iter().collect();
        if before.iter().any(|l| ids.contains(&l.id) && l.locked) {
            self.note("所选图层中有锁定层，请先解锁");
            return;
        }
        let dest = before[..slot]
            .iter()
            .filter(|l| !ids.contains(&l.id))
            .count();
        let (mut moving, mut others): (Vec<_>, Vec<_>) =
            before.iter().cloned().partition(|l| ids.contains(&l.id));
        for layer in &mut moving {
            layer.group.clone_from(&group);
        }
        others.splice(dest..dest, moving);
        if before
            .iter()
            .zip(&others)
            .all(|(a, b)| a.id == b.id && a.group == b.group)
        {
            return;
        }
        let old = self.h.doc.clone();
        self.h.doc.layers = others;
        self.filter.clear();
        self.hidden.remove(&group);
        self.reveal = true;
        self.changed(old);
        self.note(format!(
            "已移动 {} 层到「{}」    Ctrl+Z 撤销",
            ids.len(),
            group
        ));
    }

    pub fn nudge_rows(&mut self, up: bool) {
        let rows = &self.h.doc.layers;
        let selected = |l: &layerink::model::Layer| {
            l.id == self.h.doc.active || self.selection.extra.contains(&l.id)
        };
        let edge = if up {
            rows.iter().position(selected)
        } else {
            rows.iter().rposition(selected)
        };
        let Some(edge) = edge else { return };
        let target = if up {
            edge.checked_sub(1)
        } else {
            (edge + 1 < rows.len()).then_some(edge + 1)
        };
        let Some(target) = target else { return };
        // Crossing a heading lands at the near end of the neighbouring folder.
        let cross = rows[target].group != rows[edge].group;
        let after = if up { cross } else { !cross };
        self.move_rows(target + usize::from(after), target);
    }

    fn folder_run(&self, first: u64) -> Option<std::ops::Range<usize>> {
        let i = self.h.doc.index(first)?;
        let rows = &self.h.doc.layers;
        let n = rows[i..]
            .iter()
            .take_while(|l| l.group == rows[i].group)
            .count();
        Some(i..i + n)
    }

    pub fn edit_folder(&mut self, first: u64) {
        let Some(run) = self.folder_run(first) else {
            return;
        };
        let rows = &self.h.doc.layers[run];
        if rows.iter().any(|l| l.locked) {
            self.note("分组内有锁定图层，请先解锁");
            return;
        }
        let name = rows[0].group.clone();
        self.rename = Some((Rename::Folder(first), name.clone(), name, true));
    }

    pub fn rename_folder(&mut self, first: u64, name: &str) {
        let Some(run) = self.folder_run(first) else {
            return;
        };
        let original = self.h.doc.layers[run.start].group.clone();
        if original == name || name.is_empty() || self.h.doc.layers.iter().any(|l| l.group == name)
        {
            return;
        }
        let old = self.h.doc.clone();
        for l in &mut self.h.doc.layers[run] {
            l.group = name.to_owned();
        }
        if self.hidden.contains(&original) {
            self.hidden.insert(name.to_owned());
            if !self.h.doc.layers.iter().any(|l| l.group == original) {
                self.hidden.remove(&original);
            }
        }
        self.filter.clear();
        self.changed(old);
    }
}
