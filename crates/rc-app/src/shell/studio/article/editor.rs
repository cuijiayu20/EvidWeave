//! Prose uses native text selection and IME. Only structured pastes split a text run.
use super::*;
use std::ops::Range;

fn save_image(store: &Store, img: &egui::ColorImage) -> Result<Content> {
    let rgba = img
        .pixels()
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    let image = image::RgbaImage::from_raw(img.width() as u32, img.height() as u32, rgba)
        .ok_or_else(|| "剪贴板中的图片尺寸无效".to_string())?;
    let mut buf = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    api::import_image(store.root(), buf.get_ref()).map(Content::Picture)
}

fn table(s: &str) -> Option<Content> {
    let mut lines: Vec<_> = s.lines().collect();
    if lines.len() < 2 {
        return None;
    }
    let sep = if lines.iter().all(|l| l.contains('\t')) {
        '\t'
    } else if lines.iter().all(|l| l.contains('|'))
        && lines[1].contains('-')
        && lines[1].chars().all(|c| " |-:".contains(c))
    {
        lines.remove(1);
        '|'
    } else {
        return None;
    };
    let rows = lines
        .iter()
        .map(|l| {
            if sep == '|' {
                l.trim()
                    .trim_matches('|')
                    .split('|')
                    .map(|v| v.trim().to_owned())
                    .collect::<Vec<_>>()
            } else {
                l.split(sep).map(str::to_owned).collect()
            }
        })
        .collect::<Vec<_>>();
    (rows[0].len() > 1 && rows.iter().all(|r| r.len() == rows[0].len()))
        .then_some(Content::Table(rows))
}

fn reference(g: &Library, key: &str, id: &str, embed: bool) -> Option<Content> {
    let mut matches = g.cards.iter().filter(|c| c.id != id && c.title == key);
    let c = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    if embed {
        if let Some(path) = g.pictures.get(&c.id) {
            return Some(Content::Picture(path.clone()));
        }
    }
    Some(Content::Mention(c.id.clone()))
}

fn structured(s: &str, g: &Library, id: &str) -> Option<Content> {
    if let Some(t) = table(s) {
        return Some(t);
    }
    let t = s.trim();
    if let Some(eq) = t.strip_prefix("$$").and_then(|s| s.strip_suffix("$$")) {
        if !eq.is_empty() && !eq.contains("$$") {
            return Some(Content::Formula(eq.trim().into()));
        }
    }
    if !t.contains('\n') {
        if let Some(heading) = t.strip_prefix("# ") {
            return Some(Content::Heading(heading.into()));
        }
        if let Some(key) = t
            .strip_prefix('!')
            .unwrap_or(t)
            .strip_prefix("[[")
            .and_then(|k| k.strip_suffix("]]"))
        {
            return reference(g, key, id, t.starts_with('!'));
        }
    }
    None
}

// egui uses character offsets. Byte offsets would split Chinese and emoji.
fn split(s: &str, r: Range<usize>, block: Content) -> Vec<Content> {
    vec![
        Content::Paragraph(s.chars().take(r.start).collect()),
        block,
        Content::Paragraph(s.chars().skip(r.end).collect()),
    ]
}

fn set_cursor(ui: &Ui, widget: egui::Id, index: usize) {
    let mut state = egui::TextEdit::load_state(ui.ctx(), widget).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(index),
        )));
    egui::TextEdit::store_state(ui.ctx(), widget, state);
    ui.memory_mut(|m| m.request_focus(widget));
}

pub(super) fn contents(
    ui: &mut Ui,
    store: &Store,
    g: &Library,
    id: &str,
    d: &mut Draft,
    images: &mut BTreeMap<String, egui::TextureHandle>,
    action: &mut Option<Go>,
) {
    let mut change = None;
    let mut remove = None;
    let count = d.doc.blocks.len();
    let widget = |i: usize| egui::Id::unique(("note-body", store.root(), id, i));
    let last = count - 1;
    // A freshly opened record also accepts paste without an extra click.
    if ui.memory(|m| m.focused().is_none() && m.top_modal_layer().is_none())
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input(|input| {
            input
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)))
        })
    {
        if let Some(Content::Paragraph(s)) = d.doc.blocks.last() {
            set_cursor(ui, widget(last), s.chars().count());
        }
    }
    for (i, b) in d.doc.blocks.iter_mut().enumerate() {
        ui.push_id(("body", id, i), |ui| {
            let mut menu = |ui: &mut Ui| {
                if ui.button("从正文移除").clicked() {
                    remove = Some(i);
                    ui.close();
                }
            };
            match b {
                Content::Paragraph(s) => {
                    let key = widget(i);
                    if let Some((_, pos)) = d.focus_body.filter(|(row, _)| *row == i) {
                        set_cursor(ui, key, pos);
                        d.focus_body = None;
                    }
                    let mut paste = None;
                    if ui.memory(|m| m.has_focus(key)) {
                        let event=ui.input_mut(|input| {
                            let idx=input.events.iter().position(|e|matches!(e,egui::Event::PasteImage(_)) || matches!(e,egui::Event::Paste(s) if structured(s,g,id).is_some()))?;
                            Some(input.events.remove(idx))
                        });
                        paste=match event {
                            Some(egui::Event::PasteImage(image))=>Some(save_image(store,&image)),
                            Some(egui::Event::Paste(text))=>structured(&text,g,id).map(Ok),
                            _=>None,
                        };
                    }
                    let out = egui::TextEdit::multiline(s)
                        .id(key)
                        .font(FontId::proportional(16.))
                        .hint_text(if count == 1 {
                            "写下想法，或直接粘贴…"
                        } else {
                            ""
                        })
                        .frame(Frame::NONE)
                        .desired_rows(1)
                        .desired_width(f32::INFINITY)
                        .show(ui);
                    let end = s.chars().count();
                    let range = out
                        .cursor_range
                        .map(|r| {let r=r.as_sorted_char_range(); r.start.0..r.end.0})
                        .unwrap_or(end..end);
                    if let Some(result) = paste {
                        match result {
                            Ok(block) => change = Some((i, split(s, range, block))),
                            Err(e) => d.error = e,
                        }
                    } else if out.response.has_focus() && range.is_empty() {
                        let prefix: String = s.chars().take(range.start).collect();
                        // Completing a wiki link or choosing a suggestion binds the actual card id.
                        if let Some((before, query)) = prefix.rsplit_once("[[") {
                            let embed = before.ends_with('!');
                            let start = before.chars().count() - usize::from(embed);
                            let mut selected = None;
                            if let Some(name) = query.strip_suffix("]]") {
                                if out.response.changed() {
                                    selected = reference(g, name, id, embed);
                                }
                            } else if !query.contains([']', '\n']) {
                                let filter = query.to_lowercase();
                                let candidates = g
                                    .cards
                                    .iter()
                                    .filter(|c| {
                                        c.id != id && c.title.to_lowercase().contains(&filter)
                                    })
                                    .take(6);
                                for c in candidates {
                                    if ui
                                        .add(
                                            Button::new(format!("{} · {}", c.label, c.title))
                                                .frame(false)
                                                .truncate(),
                                        )
                                        .clicked()
                                    {
                                        selected = if embed && g.pictures.contains_key(&c.id) {
                                            Some(Content::Picture(g.pictures[&c.id].clone()))
                                        } else {
                                            Some(Content::Mention(c.id.clone()))
                                        };
                                    }
                                }
                            }
                            if let Some(block) = selected {
                                change = Some((i, split(s, start..range.end, block)))
                            }
                        }
                        if out.response.changed() && prefix.ends_with('\n') {
                            let line = prefix
                                .trim_end_matches('\n')
                                .rsplit('\n')
                                .next()
                                .unwrap_or("");
                            if let Some(block) = structured(line, g, id) {
                                let start = prefix.trim_end_matches('\n').chars().count()
                                    - line.chars().count();
                                change = Some((i, split(s, start..range.end, block)));
                            }
                        }
                    }
                }
                Content::Heading(s) => {
                    ui.add(
                        egui::TextEdit::singleline(s)
                            .font(FontId::proportional(21.))
                            .frame(Frame::NONE)
                            .desired_width(f32::INFINITY),
                    )
                    .context_menu(&mut menu);
                }
                Content::Formula(s) => {
                    let r = ui.add(
                        egui::TextEdit::multiline(s)
                            .desired_rows(1)
                            .frame(Frame::NONE)
                            .desired_width(f32::INFINITY),
                    );
                    r.context_menu(&mut menu);
                    if !s.trim().is_empty() {
                        crate::math::show_math_preview(ui, s, 19., true);
                    }
                }
                Content::Table(t) => {
                    let response = ui.scope(|ui| draw_table(ui, t, true)).response;
                    response.context_menu(|ui| {
                        if ui.button("增加一行").clicked() {
                            t.push(vec![String::new(); t.first().map_or(1, Vec::len)]);
                            ui.close();
                        }
                        if ui.button("增加一列").clicked() {
                            for row in t {
                                row.push(String::new());
                            }
                            ui.close();
                        }
                        menu(ui);
                    });
                }
                Content::Picture(path) => {
                    let r = picture(ui, store, path, images);
                    if r.clicked() {
                        if let Some((key, _)) = g.pictures.iter().find(|(_, p)| *p == path) {
                            if key != id {
                                *action = Some(Go::Open(key.clone()));
                            }
                        }
                    }
                    r.context_menu(|ui| {
                        if ui.button("复制图片").clicked() {
                            if let Some(im) = api::image_path(store.root(), path)
                                .ok()
                                .and_then(|p| image::open(p).ok())
                            {
                                let rgba = im.to_rgba8();
                                ui.ctx()
                                    .copy_image(egui::ColorImage::from_rgba_unmultiplied(
                                        [im.width() as usize, im.height() as usize],
                                        &rgba,
                                    ));
                            }
                            ui.close();
                        }
                        menu(ui);
                    });
                }
                Content::Mention(to) => {
                    let title = g
                        .find(to)
                        .map(|c| c.title.as_str())
                        .unwrap_or("找不到引用的卡片");
                    let article=g.find(id).is_some_and(|c|c.experiment);
                    let r = if article {ui.label(title)}else{ui.link(title)};
                    if !article && r.clicked() && g.find(to).is_some() {
                        *action = Some(Go::Open(to.clone()));
                    }
                    r.context_menu(&mut menu);
                }
            }
        });
        ui.add_space(4.);
    }
    if let Some((i, blocks)) = change {
        d.doc.blocks.splice(i..=i, blocks);
        d.focus_body = Some((i + 2, 0));
        ui.ctx().request_repaint();
    } else if let Some(i) = remove {
        d.doc.blocks.remove(i);
        if i > 0
            && i < d.doc.blocks.len()
            && matches!(d.doc.blocks[i - 1], Content::Paragraph(_))
            && matches!(d.doc.blocks[i], Content::Paragraph(_))
        {
            let Content::Paragraph(tail) = d.doc.blocks.remove(i) else {
                unreachable!()
            };
            if let Content::Paragraph(head) = &mut d.doc.blocks[i - 1] {
                d.focus_body = Some((i - 1, head.chars().count()));
                head.push_str(&tail);
            }
        }
        ui.ctx().request_repaint();
    } else {
        let r = ui
            .allocate_response(Vec2::new(ui.available_width(), 160.), Sense::click())
            .on_hover_cursor(egui::CursorIcon::Text);
        if r.clicked() {
            if let Content::Paragraph(s) = &d.doc.blocks[last] {
                set_cursor(ui, widget(last), s.chars().count());
            }
        }
    }
}
