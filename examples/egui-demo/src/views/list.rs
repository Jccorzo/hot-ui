//! A list with add and remove.

/// The list and the text of the next item.
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct List {
    pub items: Vec<String>,
    pub draft: String,
}

/// The items, each with a remove button, and a text edit with an add button.
#[hot_ui::hot_ui]
pub fn list(ui: &mut egui::Ui, list: &mut List) {
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut list.draft).hint_text("new item"));
        if ui.button("Add").clicked() && !list.draft.is_empty() {
            let item = list.draft.clone();
            list.items.push(item);
            list.draft = String::new();
        }
    });
    let mut remove = None;
    for (i, item) in list.items.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(item.as_str());
            if ui.small_button(format!("remove {i}")).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        // Not `list.items.remove(i)`: the engine has no `Vec::remove` yet.
        list.items = list
            .items
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, item)| item.clone())
            .collect();
    }
    ui.label(format!("{} items", list.items.len()));
}
