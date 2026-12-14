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
    let mut change: Option<(usize, Vec<Content>, Option<(usize, usize)>)> = None;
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
    let p = Palette::from_ui(ui);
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
                    let want_focus = d.focus_body.filter(|(row, _)| *row == i);
                    if let Some((_, pos)) = want_focus {
                        set_cursor(ui, key, pos);
                        d.focus_body = None;
                    }
                    let focused = want_focus.is_some() || ui.memory(|m| m.has_focus(key));
                    if !focused && s.contains('$') && !s.trim().is_empty() {
                        let preview = ui
                            .scope(|ui| {
                                ui.set_min_width(ui.available_width());
                                crate::math::show_rich_math_text(ui, s, 16.);
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(egui::CursorIcon::Text)
                            .on_hover_text("单击编辑此段（含行内公式）");
                        if preview.clicked() {
                            d.focus_body = Some((i, s.chars().count()));
                            ui.ctx().request_repaint();
                        }
                        preview.context_menu(&mut menu);
                        return;
                    }
                    let mut paste = None;
                    if focused {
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
                            "写下想法，输入 / 插入块，或直接粘贴…"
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
                            Ok(block) => change = Some((i, split(s, range, block), Some((i + 2, 0)))),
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
                                change = Some((i, split(s, start..range.end, block), Some((i + 2, 0))));
                            }
                        } else {
                            // Slash command menu for inserting existing block types (`/h`, `/f`, `/t`, `/m`).
                            let cur_line = prefix.rsplit('\n').next().unwrap_or(&prefix);
                            if let Some(raw_q) = cur_line.strip_prefix('/') {
                                if !raw_q.contains(char::is_whitespace) {
                                    let q = raw_q.to_lowercase();
                                    let slash_start =
                                        prefix.chars().count() - cur_line.chars().count();
                                    let items: [(&str, &str, &str); 4] = [
                                        ("h", "小节标题", "插入小节标题"),
                                        ("f", "数学公式", "插入 LaTeX 公式块"),
                                        ("t", "表格 (2×2)", "插入可编辑表格"),
                                        ("m", "引用卡片 [[", "引用当前项目卡片"),
                                    ];
                                    let matched: Vec<_> = items
                                        .iter()
                                        .copied()
                                        .filter(|(k, name, _)| {
                                            q.is_empty()
                                                || k.starts_with(&q)
                                                || name.to_lowercase().contains(&q)
                                        })
                                        .collect();
                                    if !matched.is_empty() {
                                        Frame::NONE
                                            .fill(p.bg)
                                            .stroke(Stroke::new(1., p.line))
                                            .corner_radius(6)
                                            .inner_margin(egui::Margin::symmetric(8, 4))
                                            .show(ui, |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.weak("插入块：");
                                                    for (k, name, tip) in matched {
                                                        if ui
                                                            .small_button(format!("/{k} {name}"))
                                                            .on_hover_text(tip)
                                                            .clicked()
                                                        {
                                                            match k {
                                                                "h" => {
                                                                    change = Some((
                                                                        i,
                                                                        split(
                                                                            s,
                                                                            slash_start..range.end,
                                                                            Content::Heading(
                                                                                String::new(),
                                                                            ),
                                                                        ),
                                                                        Some((i + 1, 0)),
                                                                    ));
                                                                }
                                                                "f" => {
                                                                    change = Some((
                                                                        i,
                                                                        split(
                                                                            s,
                                                                            slash_start..range.end,
                                                                            Content::Formula(
                                                                                String::new(),
                                                                            ),
                                                                        ),
                                                                        Some((i + 1, 0)),
                                                                    ));
                                                                }
                                                                "t" => {
                                                                    change = Some((
                                                                        i,
                                                                        split(
                                                                            s,
                                                                            slash_start..range.end,
                                                                            Content::Table(vec![
                                                                                vec![
                                                                                    "列 1".into(),
                                                                                    "列 2".into(),
                                                                                ],
                                                                                vec![
                                                                                    String::new(),
                                                                                    String::new(),
                                                                                ],
                                                                            ]),
                                                                        ),
                                                                        Some((i + 2, 0)),
                                                                    ));
                                                                }
                                                                _ => {
                                                                    let head: String = s
                                                                        .chars()
                                                                        .take(slash_start)
                                                                        .collect();
                                                                    let tail: String = s
                                                                        .chars()
                                                                        .skip(range.end)
                                                                        .collect();
                                                                    *s = format!("{head}[[{tail}");
                                                                    d.focus_body =
                                                                        Some((i, slash_start + 2));
                                                                    ui.ctx().request_repaint();
                                                                }
                                                            }
                                                        }
                                                    }
                                                });
                                            });
                                    }
                                }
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
                                change = Some((i, split(s, start..range.end, block), Some((i + 2, 0))));
                            }
                        }
                    }
                }
                Content::Heading(s) => {
                    let key = widget(i);
                    let want_focus = d.focus_body.filter(|(row, _)| *row == i);
                    if let Some((_, pos)) = want_focus {
                        set_cursor(ui, key, pos);
                        d.focus_body = None;
                    }
                    let focused = want_focus.is_some() || ui.memory(|m| m.has_focus(key));
                    if focused || s.trim().is_empty() {
                        ui.add(
                            egui::TextEdit::singleline(s)
                                .id(key)
                                .font(FontId::proportional(21.))
                                .hint_text("小节标题…")
                                .frame(Frame::NONE)
                                .desired_width(f32::INFINITY),
                        )
                        .context_menu(&mut menu);
                    } else {
                        let r = ui
                            .add(egui::Label::new(text(&*s, 21.).strong()).sense(Sense::click()))
                            .on_hover_cursor(egui::CursorIcon::Text)
                            .on_hover_text("单击编辑标题");
                        if r.clicked() {
                            d.focus_body = Some((i, s.chars().count()));
                            ui.ctx().request_repaint();
                        }
                        r.context_menu(&mut menu);
                    }
                }
                Content::Formula(s) => {
                    let key = widget(i);
                    let want_focus = d.focus_body.filter(|(row, _)| *row == i);
                    if let Some((_, pos)) = want_focus {
                        set_cursor(ui, key, pos);
                        d.focus_body = None;
                    }
                    let focused = want_focus.is_some() || ui.memory(|m| m.has_focus(key));
                    if focused || s.trim().is_empty() {
                        let r = ui.add(
                            egui::TextEdit::multiline(s)
                                .id(key)
                                .hint_text("输入 LaTeX 公式，例如 \\frac{a}{b}")
                                .desired_rows(1)
                                .frame(Frame::NONE)
                                .desired_width(f32::INFINITY),
                        );
                        r.context_menu(&mut menu);
                        if !s.trim().is_empty() {
                            crate::math::show_math_preview(ui, s, 19., true);
                        }
                    } else {
                        let preview = ui
                            .scope(|ui| {
                                ui.set_min_width(ui.available_width());
                                crate::math::show_math_preview(ui, s, 19., true);
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(egui::CursorIcon::Text)
                            .on_hover_text("单击编辑公式");
                        if preview.clicked() {
                            d.focus_body = Some((i, s.chars().count()));
                            ui.ctx().request_repaint();
                        }
                        preview.context_menu(&mut menu);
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
    if let Some((i, blocks, focus)) = change {
        d.doc.blocks.splice(i..=i, blocks);
        d.focus_body = focus;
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
