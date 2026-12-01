//! Draft settings, live appearance preview, and the persisted Save action.
use super::{
    App, FolderTarget, Glyph, bytes, field_label, folder_field, icon_button, palette, primary,
    progress, small, switch, title,
};
use download_manager::{
    i18n::Language,
    manager::{Command, Snapshot},
    model::{Theme, VERSION},
    updater::UpdateStatus,
};
use egui::{RichText, Stroke};
use std::path::PathBuf;

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        let language = self.applied_language;
        let colors = palette(ui.ctx());
        ui.spacing_mut().item_spacing.y = 6.;
        ui.spacing_mut().button_padding = egui::vec2(10., 6.);
        ui.spacing_mut().interact_size.y = 30.;
        ui.horizontal(|ui| {
            if icon_button(
                ui,
                Glyph::Back,
                language.text("Back to downloads · Discard unsaved changes"),
            )
            .clicked()
            {
                self.settings_open = false;
            }
            ui.label(title(language.text("Settings"), 22.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                small(ui, &format!("DownloadManager  {VERSION}"));
            });
        });
        ui.add_space(8.);
        let full = ui.available_rect_before_wrap();
        let footer_rect =
            egui::Rect::from_min_max(egui::pos2(full.left(), full.bottom() - 36.), full.max);
        let body_rect =
            egui::Rect::from_min_max(full.min, egui::pos2(full.right(), footer_rect.top() - 16.));
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
        body.set_clip_rect(body_rect.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical()
            .id_salt("settings")
            .max_height(body_rect.height())
            .auto_shrink([false, false])
            .show(&mut body, |ui| {
                settings_group(ui, language.text("Downloads"), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(language.text("Save folder"));
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), 34.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                if folder_field(
                                    ui,
                                    language,
                                    "default-folder",
                                    &mut self.settings_directory,
                                    self.folder_pending.is_some(),
                                ) {
                                    self.choose_folder(FolderTarget::Defaults);
                                }
                            },
                        );
                    });
                    ui.add_space(3.);
                    ui.separator();
                    setting_row(ui, language.text("Simultaneous downloads"), |ui| {
                        egui::ComboBox::from_id_salt("concurrency")
                            .selected_text(self.settings.concurrency.to_string())
                            .width(110.)
                            .show_ui(ui, |ui| {
                                for n in 1..=4 {
                                    ui.selectable_value(
                                        &mut self.settings.concurrency,
                                        n,
                                        n.to_string(),
                                    );
                                }
                            });
                    });
                    setting_row(ui, language.text("Parallel downloading"), |ui| {
                        switch(
                            ui,
                            &mut self.settings.parallel_downloads,
                            language.text("Parallel downloading"),
                        );
                        ui.add_enabled(
                            self.settings.parallel_downloads,
                            egui::DragValue::new(&mut self.settings.connections_per_download)
                                .range(1..=download_manager::model::MAX_CONNECTIONS),
                        )
                        .on_hover_text(language.text("Connections per file"));
                        small(ui, language.text("Connections per file"));
                    });
                    setting_row(ui, language.text("Download speed"), |ui| {
                        let mut limited = self.settings.bandwidth_kib > 0;
                        if switch(ui, &mut limited, language.text("Limit download speed")).changed() {
                            self.settings.bandwidth_kib = if limited { 1024 } else { 0 };
                        }
                        if limited {
                            ui.add(
                                egui::DragValue::new(&mut self.settings.bandwidth_kib)
                                    .range(1..=1_048_576)
                                    .suffix(" KiB/s")
                                    .speed(64.),
                            );
                        } else {
                            small(ui, language.text("Unlimited"));
                        }
                    });
                });
                ui.add_space(6.);
                settings_group(ui, language.text("Appearance & behavior"), |ui| {
                    setting_row(ui, language.text("Language"), |ui| {
                        egui::ComboBox::from_id_salt("language")
                            .selected_text(self.settings.language.native_name())
                            .width(140.)
                            .show_ui(ui, |ui| {
                                for option in Language::ALL {
                                    ui.selectable_value(&mut self.settings.language, option, option.native_name());
                                }
                            });
                    });
                    setting_row(ui, language.text("Theme"), |ui| {
                        egui::ComboBox::from_id_salt("theme")
                            .selected_text(match self.settings.theme {
                                Theme::Dark => language.text("Dark"),
                                Theme::Light => language.text("Light"),
                            })
                            .width(110.)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.settings.theme, Theme::Dark, language.text("Dark"));
                                ui.selectable_value(
                                    &mut self.settings.theme,
                                    Theme::Light,
                                    language.text("Light"),
                                );
                            });
                    });
                    ui.separator();
                    ui.scope(|ui| {
                        let widgets = &mut ui.visuals_mut().widgets;
                        let radius = egui::CornerRadius::same(3);
                        widgets.inactive.corner_radius = radius;
                        widgets.hovered.corner_radius = radius;
                        widgets.active.corner_radius = radius;
                        widgets.inactive.bg_stroke.color = colors.muted;
                        ui.checkbox(
                            &mut self.settings.splash_on_launch,
                            language.text("Show splash screen on launch"),
                        );
                        ui.checkbox(
                            &mut self.settings.splash_on_tray_open,
                            language.text("Show splash screen when opening from tray"),
                        );
                    });
                    setting_row(ui, language.text("Keep running when closed"), |ui| {
                        switch(
                            ui,
                            &mut self.settings.close_to_tray,
                            language.text("Keep downloads running in the tray when the window closes"),
                        );
                    });
                });
                ui.add_space(6.);
                settings_group(ui, language.text("Updates"), |ui| {
                    let busy = matches!(
                        snapshot.update,
                        UpdateStatus::Checking
                            | UpdateStatus::Downloading { .. }
                            | UpdateStatus::Staged(_)
                    );
                    ui.horizontal(|ui| {
                        ui.label(language.text("Check on startup"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(!busy, egui::Button::new(language.text("Check for updates")))
                                .clicked()
                            {
                                self.send(Command::CheckUpdates);
                            }
                            switch(
                                ui,
                                &mut self.settings.startup_update_check,
                                language.text("Check for updates automatically at startup"),
                            );
                        });
                    });
                    match &snapshot.update {
                        UpdateStatus::Idle => {}
                        UpdateStatus::Checking => {
                            small(ui, language.text("Checking for an update…"));
                        }
                        UpdateStatus::Current => {
                            ui.colored_label(colors.success, language.text("You're up to date."));
                        }
                        UpdateStatus::Error(error) => {
                            ui.colored_label(
                                colors.error,
                                language.text("Couldn't check for updates. Try again later."),
                            );
                            egui::CollapsingHeader::new(language.text("Error details")).show(ui, |ui| {
                                ui.label(language.text(error));
                            });
                        }
                        UpdateStatus::Available(release) => {
                            ui.label(
                                title(language.format("Version {version} is available", &[("version", release.version.to_string())]), 15.)
                                    .color(colors.success),
                            );
                            small(
                                ui,
                                language.text("Downloads pause during installation. Files and settings are kept."),
                            );
                            if ui.add(primary(ui, language.text("Download and install"))).clicked() {
                                self.send(Command::InstallUpdate);
                            }
                        }
                        UpdateStatus::Downloading { bytes: done, total } => {
                            small(
                                ui,
                                &language.format("Downloading update · {done} / {total}", &[("done", bytes(*done)), ("total", bytes(*total))]),
                            );
                            progress(ui, *done as f32 / (*total).max(1) as f32, colors.accent);
                        }
                        UpdateStatus::Staged(_) => {
                            small(ui, language.text("Update verified. Saving your queue before restarting…"));
                        }
                    }
                });
            });
        let mut draft = self.settings.clone();
        draft.default_directory = PathBuf::from(&self.settings_directory);
        let changed = draft != snapshot.state.settings;
        let mut footer = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_max(
                    footer_rect.min,
                    egui::pos2(footer_rect.right() - 128., footer_rect.bottom()),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        if let Some(error) = self.local_error.as_ref().or(snapshot.notice.as_ref()) {
            footer
                .add(
                    egui::Label::new(
                        RichText::new(language.error_summary(error))
                            .size(12.)
                            .color(colors.error),
                    )
                    .truncate(),
                )
                .on_hover_text(error);
        } else if self.saved_settings && !changed {
            small(&mut footer, language.text("All changes saved"));
        } else if changed {
            small(&mut footer, language.text("Unsaved changes"));
        } else {
            small(&mut footer, language.text("Changes apply after saving"));
        }
        let save_rect = egui::Rect::from_min_max(
            egui::pos2(footer_rect.right() - 116., footer_rect.top()),
            footer_rect.max,
        );
        let mut save = ui.new_child(egui::UiBuilder::new().max_rect(save_rect));
        if save
            .add_enabled(
                changed,
                primary(&save, language.text("Save changes")).min_size(save_rect.size()),
            )
            .clicked()
        {
            self.saved_settings = self.send(Command::Settings(draft));
        }
    }
}

fn settings_group(ui: &mut egui::Ui, label: &str, contents: impl FnOnce(&mut egui::Ui)) {
    field_label(ui, label);
    ui.add_space(1.);
    egui::Frame::new()
        .fill(palette(ui.ctx()).surface)
        .stroke(Stroke::new(1.0_f32, palette(ui.ctx()).border))
        .corner_radius(8.)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui);
        });
}
fn setting_row(ui: &mut egui::Ui, label: &str, contents: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.);
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), contents);
    });
}
