#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod tasks;
mod view;

use anyhow::Result;
use eframe::egui;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use tasks::{Event, Icons, Watch};
use wowforge_core::providers::{Download, Offer};
use wowforge_core::{self as core, Addon, Flavor, Game, Settings};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Installed,
    Discover,
    Settings,
}

struct App {
    settings: Settings,
    addons: Vec<Addon>,
    updates: BTreeMap<String, Offer>,
    results: Vec<Offer>,
    resolved: BTreeMap<String, Offer>,
    page: Page,
    source: &'static str,
    filter: String,
    query: String,
    updates_only: bool,
    selected_addon: String,
    notice: String,
    status: String,
    key: String,
    busy: bool,
    reload: bool,
    pending_zip: Option<PathBuf>,
    browser_zip: Option<Offer>,
    watch: Option<Watch>,
    watch_polled: Instant,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    icons: Icons,
    demo: bool,
    demo_results: Vec<Offer>,
}

#[derive(Deserialize)]
struct DemoEntry {
    offer: Offer,
    previous: String,
    previous_id: String,
}

impl App {
    fn new(ctx: &egui::Context, demo: bool, page: Page) -> Self {
        view::configure(ctx);
        let (tx, rx) = mpsc::channel();
        let (mut settings, notice) = if demo {
            (
                Settings {
                    games: vec![
                        Game {
                            flavor: Flavor::Retail,
                            path: "World of Warcraft/_retail_".into(),
                        },
                        Game {
                            flavor: Flavor::Era,
                            path: "World of Warcraft/_classic_era_".into(),
                        },
                    ],
                    selected: 0,
                },
                String::new(),
            )
        } else {
            match Settings::load() {
                Ok(settings) => (settings, String::new()),
                Err(error) => (Settings::default(), format!("{error:#}")),
            }
        };
        if !demo && notice.is_empty() && settings.games.is_empty() {
            settings.add_games(core::discover_roots());
            if !settings.games.is_empty() {
                let _ = settings.save();
            }
        }
        let mut app = Self {
            settings,
            page,
            notice,
            demo,
            tx,
            rx,
            addons: vec![],
            updates: BTreeMap::new(),
            results: vec![],
            resolved: BTreeMap::new(),
            source: "CurseForge",
            filter: String::new(),
            query: String::new(),
            updates_only: false,
            selected_addon: String::new(),
            status: String::new(),
            key: tasks::environment_key(),
            busy: false,
            reload: !demo,
            pending_zip: None,
            browser_zip: None,
            watch: None,
            watch_polled: Instant::now(),
            icons: Icons::new(ctx),
            demo_results: vec![],
        };
        if demo {
            let entries: Vec<DemoEntry> =
                serde_json::from_str(include_str!("demo.json")).expect("valid demo data");
            for entry in entries {
                let mut installed = entry.offer.addon.clone();
                installed.version = entry.previous;
                installed.artifact = entry.previous_id;
                if entry.offer.newer_than(&installed) {
                    app.updates
                        .insert(installed.id.clone(), entry.offer.clone());
                }
                app.addons.push(installed);
                app.demo_results.push(entry.offer);
            }
            app.results.clone_from(&app.demo_results);
            app.selected_addon = app
                .demo_results
                .iter()
                .find(|offer| {
                    offer.addon.name
                        == if page == Page::Discover {
                            "Details! Damage Meter"
                        } else {
                            "Plater Nameplates"
                        }
                })
                .map(|offer| offer.addon.id.clone())
                .unwrap_or_default();
        }
        app
    }

    fn game(&self) -> Option<Game> {
        self.settings
            .games
            .get(self.settings.selected)
            .cloned()
            .or_else(|| self.settings.games.first().cloned())
    }

    fn update_all(&mut self, ctx: &egui::Context) {
        let Some(game) = self.game() else { return };
        let offers: Vec<_> = self
            .updates
            .values()
            .filter(|offer| !matches!(offer.download, Download::Browser { .. }))
            .cloned()
            .collect();
        let key = self.key.clone();
        let updates = self.updates.clone();
        self.spawn(ctx, "Installing available updates…", move || {
            let (addons, errors) = tasks::bulk_install(&game, &key, &offers)?;
            let remaining = updates
                .into_iter()
                .filter(|(id, offer)| {
                    addons
                        .iter()
                        .find(|row| row.id == *id)
                        .is_some_and(|row| offer.newer_than(row))
                })
                .collect();
            Ok(Event::Bulk(addons, remaining, errors))
        });
    }

    fn select_zip(&mut self, ctx: &egui::Context, offer: Option<Offer>) {
        self.browser_zip = offer;
        self.choose_zip(ctx);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.take_events();
        if self.reload && !self.busy {
            self.read_library(ctx);
        }
        if !self.demo
            && !self.busy
            && self.game().is_some()
            && self.pending_zip.is_none()
            && let Some(zip) = tasks::find_dropped(ctx)
        {
            self.browser_zip = None;
            self.pending_zip = Some(zip);
        }
        if self.watch_polled.elapsed() >= Duration::from_secs(2) {
            self.watch_polled = Instant::now();
            tasks::check_watch(self, ctx);
        } else if self
            .watch
            .as_ref()
            .is_some_and(|watch| watch.detected.is_none())
        {
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        self.render(ctx);
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let demo = args.iter().any(|arg| arg == "--demo");
    let page = if args.iter().any(|arg| arg == "--discover") {
        Page::Discover
    } else {
        Page::Installed
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 730.0])
            .with_min_inner_size([860.0, 560.0])
            .with_app_id("io.decurseforge.app"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "DecurseForge",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, demo, page)))),
    )
    .map_err(|error| anyhow::anyhow!("{error}"))
}
