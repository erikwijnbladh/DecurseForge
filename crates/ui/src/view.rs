use crate::{App, Page};
use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin,
    Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
};

use wowforge_core::providers::{Download, Offer};
use wowforge_core::{Addon, Flavor};

const BG: Color32 = Color32::from_rgb(21, 24, 28);
const BAR: Color32 = Color32::from_rgb(25, 29, 34);
const CARD: Color32 = Color32::from_rgb(29, 34, 41);
const HOVER: Color32 = Color32::from_rgb(40, 47, 56);
const SELECTED: Color32 = Color32::from_rgb(43, 45, 49);
const LINE: Color32 = Color32::from_rgb(53, 61, 71);
const INK: Color32 = Color32::from_rgb(239, 241, 244);
const QUIET: Color32 = Color32::from_rgb(159, 173, 187);
const DIM: Color32 = Color32::from_rgb(122, 138, 155);
const BRASS: Color32 = Color32::from_rgb(240, 186, 121);
const GREEN: Color32 = Color32::from_rgb(139, 192, 161);

pub fn configure(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Geist".into(),
        egui::FontData::from_static(include_bytes!("../assets/Geist-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "Geist Semibold".into(),
        egui::FontData::from_static(include_bytes!("../assets/Geist-Semibold.ttf")).into(),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Geist".into());
    let mut strong = fonts.families[&FontFamily::Proportional].clone();
    strong.insert(0, "Geist Semibold".into());
    fonts
        .families
        .insert(FontFamily::Name("strong".into()), strong);
    ctx.set_fonts(fonts);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size.y = 31.0;
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BG;
        style.visuals.window_fill = CARD;
        style.visuals.extreme_bg_color = BG;
        style.visuals.override_text_color = Some(INK);
        style.visuals.selection.bg_fill = SELECTED;
        style.visuals.selection.stroke = Stroke::new(1.0_f32, BRASS);
        for widget in [
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
            &mut style.visuals.widgets.open,
        ] {
            widget.corner_radius = CornerRadius::same(7);
            widget.bg_stroke = Stroke::new(1.0_f32, LINE);
            widget.fg_stroke = Stroke::new(1.0_f32, INK);
        }
        style.visuals.widgets.inactive.weak_bg_fill = BAR;
        style.visuals.widgets.hovered.weak_bg_fill = HOVER;
        style.visuals.widgets.active.weak_bg_fill = SELECTED;
    });
}

fn text(value: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(value).size(size).color(color)
}

fn strong(value: impl Into<String>, size: f32, color: Color32) -> RichText {
    text(value, size, color).family(FontFamily::Name("strong".into()))
}

fn heading(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(strong(title, 35.0, INK));
    ui.add_space(-2.0);
    ui.label(text(subtitle, 13.0, QUIET));
}

fn action(ui: &mut Ui, title: impl Into<String>, primary: bool) -> egui::Response {
    let mut button = Button::new(strong(title, 13.0, if primary { BG } else { INK }));
    if primary {
        button = button.fill(BRASS).stroke(Stroke::NONE);
    }
    ui.add(button.min_size(vec2(0.0, 33.0)))
}

fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(17)
}

fn input<'a>(value: &'a mut String, hint: &str) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(value)
        .hint_text(text(hint, 13.0, DIM))
        .margin(vec2(11.0, 8.0))
}

fn name(addon: &Addon) -> &str {
    match addon.name.as_str() {
        "DBM - Deadly Boss Mods (DBM-Core)" => "Deadly Boss Mods",
        "Raider.IO Mythic Plus, Raid Progress, and Recruitment" => "Raider.IO",
        _ => &addon.name,
    }
}

fn version(version: &str) -> &str {
    version
        .strip_prefix("Details.")
        .or_else(|| version.strip_prefix("Plater-"))
        .unwrap_or(version)
}

fn line_label(
    ui: &Ui,
    value: &str,
    color: Color32,
    size: f32,
    [left, right, center]: [f32; 3],
    mono: bool,
) {
    let mut job = egui::text::LayoutJob::simple(
        value.to_owned(),
        FontId::new(
            size,
            if mono {
                FontFamily::Monospace
            } else {
                FontFamily::Proportional
            },
        ),
        color,
        (right - left).max(0.0),
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let offset = galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(left, center - offset), galley, color);
}

fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 13.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.0, color);
}

fn mark(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(27.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 7, BRASS);
    let c = rect.center();
    let points = [
        c + vec2(-6.0, 6.0),
        c + vec2(-6.0, -6.0),
        c + vec2(1.0, -6.0),
        c + vec2(6.0, -1.0),
        c + vec2(6.0, 1.0),
        c + vec2(1.0, 6.0),
        c + vec2(-6.0, 6.0),
    ];
    p.add(egui::Shape::line(points.to_vec(), Stroke::new(1.6_f32, BG)));
    p.line_segment(
        [c + vec2(-2.0, 1.0), c + vec2(2.0, 1.0)],
        Stroke::new(1.6_f32, BG),
    );
}

impl App {
    pub fn render(&mut self, ctx: &egui::Context) {
        let title = self
            .game()
            .map(|game| game.flavor.name())
            .unwrap_or("Choose installation");
        egui::TopBottomPanel::top("navigation")
            .frame(
                Frame::new()
                    .fill(BAR)
                    .stroke(Stroke::new(1.0_f32, LINE))
                    .inner_margin(Margin::symmetric(22, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    mark(ui);
                    ui.label(strong("DecurseForge", 17.0, INK));
                    ui.add_space(24.0);
                    for (page, label) in [
                        (Page::Installed, "Installed"),
                        (Page::Discover, "Discover"),
                        (Page::Settings, "Settings"),
                    ] {
                        let selected = self.page == page;
                        let button =
                            Button::new(text(label, 14.0, if selected { INK } else { QUIET }))
                                .fill(if selected {
                                    HOVER
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(Stroke::NONE);
                        if ui.add(button.min_size(vec2(76.0, 32.0))).clicked() {
                            self.page = page;
                            if self.demo && page == Page::Discover {
                                self.selected_addon = "cf:61284".into();
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(!self.busy && self.watch.is_none(), |ui| {
                            egui::ComboBox::from_id_salt("flavor")
                                .width(134.0)
                                .selected_text(text(title, 13.0, INK))
                                .show_ui(ui, |ui| {
                                    for (index, game) in self.settings.games.iter().enumerate() {
                                        if ui
                                            .selectable_label(
                                                self.settings.selected == index,
                                                game.flavor.name(),
                                            )
                                            .on_hover_text(game.path.display().to_string())
                                            .clicked()
                                        {
                                            self.settings.selected = index;
                                            if !self.demo {
                                                if let Err(error) = self.settings.save() {
                                                    self.notice = error.to_string();
                                                }
                                                self.reload = true;
                                            }
                                        }
                                    }
                                    if !self.demo && ui.button("Add installation…").clicked() {
                                        self.page = Page::Settings;
                                    }
                                });
                        });
                    });
                });
            });
        egui::TopBottomPanel::bottom("status")
            .frame(
                Frame::new()
                    .fill(BAR)
                    .stroke(Stroke::new(1.0_f32, LINE))
                    .inner_margin(Margin::symmetric(22, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let active = self.busy || self.watch.is_some();
                    dot(ui, if active { BRASS } else { GREEN });
                    let message = if self.notice.is_empty() {
                        if self.status.is_empty() {
                            if self.demo {
                                "Design preview · live CurseForge catalog snapshot"
                            } else {
                                "Ready"
                            }
                        } else {
                            &self.status
                        }
                    } else {
                        &self.notice
                    };
                    ui.add(egui::Label::new(text(message, 12.0, QUIET)).truncate())
                        .on_hover_text(message);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(game) = self.game() {
                            ui.label(
                                text(
                                    format!("{}/Interface/AddOns", game.flavor.folder()),
                                    11.0,
                                    DIM,
                                )
                                .monospace(),
                            )
                            .on_hover_text(
                                game.path.join("Interface/AddOns").display().to_string(),
                            );
                        }
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(26, 22)),
            )
            .show(ctx, |ui| {
                if self.game().is_none() && self.page != Page::Settings {
                    self.empty(ui);
                    return;
                }
                match self.page {
                    Page::Installed => self.installed(ui),
                    Page::Discover => self.discover(ui),
                    Page::Settings => self.settings(ui),
                }
            });
        self.modal(ctx);
    }

    fn empty(&mut self, ui: &mut Ui) {
        heading(
            ui,
            "Installations",
            "Choose a World of Warcraft folder to see your addon library.",
        );
        ui.add_space(22.0);
        if action(ui, "Add installation…", true).clicked() {
            self.choose_root(ui.ctx());
        }
    }

    fn installed(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let label = if self.updates.is_empty() {
                    format!("{} installed", self.addons.len())
                } else {
                    format!(
                        "{} installed  /  {} updates available",
                        self.addons.len(),
                        self.updates.len()
                    )
                };
                heading(ui, "Installed add-ons", &label);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let direct = self
                    .updates
                    .values()
                    .filter(|offer| !matches!(offer.download, Download::Browser { .. }))
                    .count();
                ui.add_enabled_ui(!self.busy, |ui| {
                    if direct > 0
                        && action(
                            ui,
                            if direct == 1 {
                                "Update 1 add-on".to_owned()
                            } else {
                                format!("Update {direct} add-ons")
                            },
                            true,
                        )
                        .clicked()
                    {
                        self.update_all(ui.ctx());
                    }
                    if action(ui, "Install ZIP…", false).clicked() {
                        self.select_zip(ui.ctx(), None);
                    }
                });
            });
        });
        ui.add_space(17.0);

        let filtered: Vec<_> = self
            .addons
            .iter()
            .filter(|row| {
                (!self.updates_only || self.updates.contains_key(&row.id))
                    && name(row)
                        .to_lowercase()
                        .contains(&self.filter.trim().to_lowercase())
            })
            .cloned()
            .collect();
        let selected = filtered
            .iter()
            .find(|row| row.id == self.selected_addon)
            .or(filtered.first())
            .cloned();
        let width = ui.available_width();
        let detail = if width >= 980.0 { 316.0 } else { 281.0 };
        let gap = 17.0;
        let pane = width - detail - gap;
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(pane, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(pane);
                ui.horizontal(|ui| {
                    ui.add(
                        input(&mut self.filter, "Filter installed add-ons")
                            .desired_width((pane - 243.0).max(135.0)),
                    );
                    if ui
                        .selectable_label(self.updates_only, text("Updates only", 12.0, QUIET))
                        .clicked()
                    {
                        self.updates_only = !self.updates_only;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.busy, Button::new(text("Check updates", 12.0, INK)))
                            .clicked()
                        {
                            self.check(ui.ctx());
                        }
                    });
                });
                ui.add_space(6.0);
                self.library_table(ui, &filtered, selected.as_ref(), pane);
            });
            ui.add_space(gap - ui.spacing().item_spacing.x);
            ui.allocate_ui_with_layout(vec2(detail, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(detail);
                if let Some(selected) = selected {
                    self.inspector(ui, &selected, self.updates.get(&selected.id).cloned(), true);
                } else {
                    card().inner_margin(18).show(ui, |ui| {
                        ui.set_width(detail - 38.0);
                        ui.label(text("Install from ZIP", 17.0, INK).strong());
                        ui.label(text(
                            "Drop an add-on archive anywhere in this window.",
                            13.0,
                            QUIET,
                        ));
                    });
                }
            });
        });
    }

    fn library_table(&mut self, ui: &mut Ui, rows: &[Addon], selected: Option<&Addon>, width: f32) {
        card().show(ui, |ui| {
            ui.set_width(width - 2.0);
            let columns = [17.0, width * 0.47, width * 0.64, width * 0.81, width - 15.0];
            let (header, _) = ui.allocate_exact_size(vec2(width - 2.0, 39.0), Sense::hover());
            for (index, label) in ["Add-on", "Source", "Installed", "Available"]
                .iter()
                .enumerate()
            {
                line_label(
                    ui,
                    label,
                    QUIET,
                    12.0,
                    [
                        header.left() + columns[index],
                        header.left() + columns[index + 1] - 8.0,
                        header.center().y,
                    ],
                    false,
                );
            }
            let row_height = 54.0;
            egui::ScrollArea::vertical()
                .id_salt("library-table")
                .auto_shrink([false, true])
                .max_height((ui.available_height() - 3.0).max(row_height))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if rows.is_empty() {
                        ui.allocate_ui_with_layout(
                            vec2(width - 2.0, 110.0),
                            Layout::centered_and_justified(egui::Direction::TopDown),
                            |ui| {
                                ui.label(text("No add-ons match this view", 13.0, QUIET));
                            },
                        );
                    }
                    for row in rows {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(width - 2.0, row_height), Sense::click());
                        let active = selected.is_some_and(|selected| selected.id == row.id);
                        if active || response.hovered() {
                            ui.painter().rect_filled(
                                rect.shrink2(vec2(5.0, 2.0)),
                                8,
                                if active { SELECTED } else { HOVER },
                            );
                        }
                        if active {
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    rect.left_top() + vec2(5.0, 11.0),
                                    vec2(2.0, 32.0),
                                ),
                                1,
                                BRASS,
                            );
                        }
                        ui.painter().line_segment(
                            [
                                rect.left_top() + vec2(16.0, 0.0),
                                rect.right_top() - vec2(16.0, 0.0),
                            ],
                            Stroke::new(1.0_f32, LINE.linear_multiply(0.55)),
                        );
                        self.icon(
                            ui,
                            row,
                            Rect::from_center_size(
                                pos2(rect.left() + 33.0, rect.center().y),
                                Vec2::splat(29.0),
                            ),
                        );
                        let left = rect.left();
                        let mid = rect.center().y;
                        let update = self.updates.get(&row.id);
                        line_label(
                            ui,
                            name(row),
                            INK,
                            14.0,
                            [left + 55.0, left + columns[1] - 9.0, mid],
                            false,
                        );
                        line_label(
                            ui,
                            row.source.name(),
                            QUIET,
                            12.0,
                            [left + columns[1], left + columns[2] - 6.0, mid],
                            false,
                        );
                        line_label(
                            ui,
                            version(&row.version),
                            QUIET,
                            11.0,
                            [left + columns[2], left + columns[3] - 8.0, mid],
                            true,
                        );
                        line_label(
                            ui,
                            update.map_or("—", |offer| version(&offer.addon.version)),
                            if update.is_some() { BRASS } else { DIM },
                            11.0,
                            [left + columns[3], left + columns[4], mid],
                            true,
                        );
                        if response.on_hover_text(&row.name).clicked() {
                            self.selected_addon.clone_from(&row.id);
                        }
                    }
                    ui.add_space(6.0);
                });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(text("Drop a ZIP to install it", 12.0, DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.demo
                    && ui
                        .add_enabled(!self.busy, Button::new(text("Back up WTF", 12.0, QUIET)))
                        .clicked()
                {
                    self.backup(ui.ctx());
                }
            });
        });
    }

    fn discover(&mut self, ui: &mut Ui) {
        heading(
            ui,
            "Discover add-ons",
            "Search packages for the selected installation.",
        );
        ui.add_space(17.0);
        let width = ui.available_width();
        let detail = if width >= 980.0 { 316.0 } else { 281.0 };
        let gap = 17.0;
        let pane = width - detail - gap;
        let height = ui.available_height();
        let selected = self
            .results
            .iter()
            .find(|row| row.addon.id == self.selected_addon)
            .or(self.results.first())
            .cloned();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(pane, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(pane);
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("source")
                        .selected_text(self.source)
                        .width(111.0)
                        .show_ui(ui, |ui| {
                            for provider in ["CurseForge", "GitHub", "WoWInterface", "Tukui"] {
                                if ui
                                    .selectable_value(&mut self.source, provider, provider)
                                    .clicked()
                                {
                                    self.results.clear();
                                }
                            }
                        });
                    let hint = if self.source == "GitHub" {
                        "Paste an owner/repository or GitHub link"
                    } else {
                        "Search add-ons"
                    };
                    let query = ui
                        .add(input(&mut self.query, hint).desired_width((pane - 210.0).max(120.0)));
                    let enter =
                        query.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if (action(ui, "Search", true).clicked() || enter) && !self.busy {
                        self.search(ui.ctx());
                    }
                });
                ui.add_space(8.0);
                card().show(ui, |ui| {
                    ui.set_width(pane - 2.0);
                    let (header, _) =
                        ui.allocate_exact_size(vec2(pane - 2.0, 41.0), Sense::hover());
                    line_label(
                        ui,
                        &format!("{} results", self.results.len()),
                        QUIET,
                        12.0,
                        [
                            header.left() + 17.0,
                            header.right() - 16.0,
                            header.center().y,
                        ],
                        false,
                    );
                    let results = self.results.clone();
                    egui::ScrollArea::vertical()
                        .id_salt("discover-results")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if results.is_empty() {
                                ui.allocate_ui_with_layout(
                                    vec2(pane - 2.0, 110.0),
                                    Layout::centered_and_justified(egui::Direction::TopDown),
                                    |ui| {
                                        ui.label(text(
                                            "Search a provider to find add-ons",
                                            13.0,
                                            QUIET,
                                        ));
                                    },
                                );
                            }
                            for row in results {
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(pane - 2.0, 62.0), Sense::click());
                                let active = selected
                                    .as_ref()
                                    .is_some_and(|offer| offer.addon.id == row.addon.id);
                                if active || response.hovered() {
                                    ui.painter().rect_filled(
                                        rect.shrink2(vec2(5.0, 2.0)),
                                        8,
                                        if active { SELECTED } else { HOVER },
                                    );
                                }
                                if active {
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(
                                            rect.left_top() + vec2(5.0, 13.0),
                                            vec2(2.0, 36.0),
                                        ),
                                        1,
                                        BRASS,
                                    );
                                }
                                ui.painter().line_segment(
                                    [
                                        rect.left_top() + vec2(16.0, 0.0),
                                        rect.right_top() - vec2(16.0, 0.0),
                                    ],
                                    Stroke::new(1.0_f32, LINE.linear_multiply(0.55)),
                                );
                                self.icon(
                                    ui,
                                    &row.addon,
                                    Rect::from_center_size(
                                        pos2(rect.left() + 35.0, rect.center().y),
                                        Vec2::splat(32.0),
                                    ),
                                );
                                let left = rect.left() + 61.0;
                                let right = rect.right() - 17.0;
                                line_label(
                                    ui,
                                    name(&row.addon),
                                    INK,
                                    15.0,
                                    [left, right, rect.center().y - 10.0],
                                    false,
                                );
                                let summary = if row.summary.is_empty() {
                                    &row.author
                                } else {
                                    &row.summary
                                };
                                line_label(
                                    ui,
                                    summary,
                                    QUIET,
                                    12.0,
                                    [left, right, rect.center().y + 11.0],
                                    false,
                                );
                                if response.on_hover_text(&row.addon.name).clicked() {
                                    self.selected_addon = row.addon.id;
                                }
                            }
                            ui.add_space(6.0);
                        });
                });
            });
            ui.add_space(gap - ui.spacing().item_spacing.x);
            ui.allocate_ui_with_layout(vec2(detail, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(detail);
                if let Some(offer) = selected {
                    self.inspector(ui, &offer.addon, Some(offer.clone()), false);
                }
            });
        });
    }

    fn inspector(&mut self, ui: &mut Ui, addon: &Addon, offer: Option<Offer>, installed: bool) {
        let width = ui.available_width();
        let detail = offer.clone().or_else(|| {
            self.demo_results
                .iter()
                .find(|row| row.addon.id == addon.id)
                .cloned()
        });
        let target = self
            .game()
            .map(|game| game.flavor)
            .unwrap_or(Flavor::Retail);
        card().inner_margin(17).show(ui, |ui| {
            ui.set_width(width - 36.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                self.icon(ui, addon, rect);
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(strong(name(addon), 18.0, INK)).truncate())
                        .on_hover_text(&addon.name);
                    let author = detail
                        .as_ref()
                        .map(|row| row.author.as_str())
                        .filter(|name| !name.is_empty());
                    ui.label(text(author.unwrap_or(addon.source.name()), 12.0, QUIET));
                });
            });
            if let Some(detail) = &detail
                && !detail.summary.is_empty()
            {
                ui.add_space(5.0);
                ui.label(text(&detail.summary, 13.0, QUIET));
            }
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(2.0);
            self.property(ui, "Source", addon.source.name(), false, QUIET);
            self.property(ui, "Installation", target.name(), false, QUIET);
            if installed {
                self.property(ui, "Installed", version(&addon.version), true, INK);
            }
            if let Some(offer) = offer {
                self.property(
                    ui,
                    if installed { "Available" } else { "File" },
                    version(&offer.addon.version),
                    true,
                    BRASS,
                );
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(3.0);
                self.offer_actions(ui, offer, installed);
            } else if installed {
                let folders = addon.folders.len();
                if folders > 0 {
                    self.property(ui, "Tracked folders", &folders.to_string(), true, INK);
                }
            }
        });
    }

    fn property(&self, ui: &mut Ui, label: &str, value: &str, mono: bool, color: Color32) {
        ui.horizontal(|ui| {
            ui.label(text(label, 12.0, QUIET));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = text(value, 12.0, color);
                ui.add(egui::Label::new(if mono { label.monospace() } else { label }).truncate())
                    .on_hover_text(value);
            });
        });
    }

    fn offer_actions(&mut self, ui: &mut Ui, offer: Offer, installed: bool) {
        if !self.demo
            && !installed
            && !self.busy
            && !self.resolved.contains_key(&offer.addon.id)
            && matches!(offer.download, Download::Browser { .. })
        {
            self.resolve(ui.ctx(), offer.clone());
        }
        ui.add_enabled_ui(!self.busy, |ui| match &offer.download {
            Download::Browser { filename, .. } => {
                let detected = self
                    .watch
                    .as_ref()
                    .filter(|watch| watch.offer.addon.id == offer.addon.id)
                    .and_then(|watch| watch.detected.clone());
                let watching = self
                    .watch
                    .as_ref()
                    .is_some_and(|watch| watch.offer.addon.id == offer.addon.id);
                ui.label(text("Browser download", 15.0, INK).strong());
                ui.label(text(
                    "The author requires downloading this file on CurseForge.",
                    12.0,
                    QUIET,
                ));
                ui.add_space(4.0);
                if let Some(path) = detected {
                    ui.label(text("ZIP found in Downloads", 12.0, GREEN));
                    if action(ui, "Review ZIP…", true).clicked() {
                        self.pending_zip = Some(path);
                        self.browser_zip = Some(offer.clone());
                    }
                } else {
                    if action(ui, "Open on CurseForge", true).clicked() {
                        self.open_download(offer.clone());
                    }
                    if watching {
                        ui.label(text("Watching Downloads…", 12.0, QUIET))
                            .on_hover_text(filename);
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.link("Choose ZIP…").clicked() {
                        self.select_zip(ui.ctx(), Some(offer.clone()));
                    }
                    if watching {
                        if ui.link("Stop watching").clicked() {
                            self.watch = None;
                        }
                    } else if !self.demo
                        && !self.resolved.contains_key(&offer.addon.id)
                        && ui.link("Find alternate").clicked()
                    {
                        self.resolve(ui.ctx(), offer);
                    }
                });
            }
            _ => {
                let verb = if installed { "Update" } else { "Install" };
                if action(ui, format!("{verb} from {}", offer.provider()), true).clicked() {
                    if self.demo {
                        self.notice = format!("{verb} preview · no game files changed");
                    } else {
                        self.fetch(ui.ctx(), offer);
                    }
                }
            }
        });
    }

    fn icon(&mut self, ui: &Ui, row: &Addon, rect: Rect) {
        ui.painter().rect_filled(rect, 7, HOVER);
        if let Some(texture) = self.icons.get(&row.icon) {
            egui::Image::new(egui::load::SizedTexture::new(texture, rect.size()))
                .corner_radius(7)
                .paint_at(ui, rect);
        } else {
            let initial = name(row).chars().next().unwrap_or('?');
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                initial,
                FontId::proportional(14.0),
                QUIET,
            );
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        heading(
            ui,
            "Settings",
            "Installations, provider access and backups.",
        );
        ui.add_space(17.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            let width = ui.available_width().min(760.0) - 38.0;
            card().inner_margin(17).show(ui, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.label(text("Game installations", 18.0, INK).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(!self.busy, Button::new("Add installation…"))
                            .clicked()
                        {
                            self.choose_root(ui.ctx());
                        }
                    });
                });
                for game in &self.settings.games {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(text(game.flavor.name(), 14.0, INK));
                        ui.label(text(game.path.display().to_string(), 12.0, QUIET).monospace());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Open folder").clicked() && !self.demo {
                                let _ = open::that_detached(&game.path);
                            }
                        });
                    });
                }
            });
            card().inner_margin(17).show(ui, |ui| {
                ui.set_width(width);
                ui.label(text("CurseForge API key", 18.0, INK).strong());
                ui.horizontal(|ui| {
                    ui.add(
                        input(&mut self.key, "Enter API key")
                            .password(true)
                            .desired_width((width - 195.0).max(150.0)),
                    );
                    ui.hyperlink_to("Get a key ↗", "https://console.curseforge.com/");
                });
                ui.label(text(
                    "Used for this session. Set CURSEFORGE_API_KEY to load it at startup.",
                    12.0,
                    QUIET,
                ));
            });
            card().inner_margin(17).show(ui, |ui| {
                ui.set_width(width);
                ui.label(text("Installed addons and settings", 18.0, INK).strong());
                ui.add_enabled_ui(!self.busy && self.game().is_some(), |ui| {
                    ui.horizontal(|ui| {
                        if action(ui, "Import from CurseForge…", false).clicked() {
                            self.import(ui.ctx());
                        }
                        if action(ui, "Back up WTF", false).clicked() {
                            self.backup(ui.ctx());
                        }
                    });
                });
            });
        });
    }

    fn modal(&mut self, ctx: &egui::Context) {
        let Some(path) = self.pending_zip.clone() else {
            return;
        };
        let Some(game) = self.game() else {
            self.pending_zip = None;
            return;
        };
        let mut dismiss = false;
        let mut confirm = false;
        egui::Modal::new(egui::Id::new("install-zip")).show(ctx, |ui| {
            ui.set_width(405.0);
            ui.label(text("Install addon ZIP", 21.0, INK).strong());
            ui.label(
                text(
                    path.file_name()
                        .and_then(std::ffi::OsStr::to_str)
                        .unwrap_or("Addon ZIP"),
                    13.0,
                    QUIET,
                )
                .monospace(),
            );
            ui.label(text(
                format!("Destination · {}", game.flavor.name()),
                13.0,
                QUIET,
            ));
            if let Some(offer) = &self.browser_zip {
                ui.label(text(format!("Project · {}", offer.addon.name), 13.0, QUIET));
            }
            ui.add_space(9.0);
            ui.horizontal(|ui| {
                confirm = action(ui, "Install ZIP", true).clicked();
                dismiss = action(ui, "Cancel", false).clicked();
            });
        });
        if confirm {
            self.pending_zip = None;
            let offer = self.browser_zip.take();
            self.watch = None;
            self.install_selected_zip(ctx, path, offer);
        } else if dismiss {
            self.pending_zip = None;
            self.browser_zip = None;
        }
    }
}
