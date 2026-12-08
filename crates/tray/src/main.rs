#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use anyhow::{Context, Result};
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
struct UiProcess(Arc<AtomicBool>);

impl UiProcess {
    fn open(&mut self) -> Result<()> {
        if self.0.load(Ordering::Acquire) {
            return Ok(());
        }
        let name = if cfg!(target_os = "windows") {
            "wowforge-ui.exe"
        } else {
            "wowforge-ui"
        };
        let bin = std::env::current_exe()?.with_file_name(name);
        let mut child = Command::new(&bin)
            .spawn()
            .with_context(|| format!("Opening {}", bin.display()))?;
        self.0.store(true, Ordering::Release);
        let running = Arc::clone(&self.0);
        std::thread::spawn(move || {
            let _ = child.wait();
            running.store(false, Ordering::Release);
        });
        Ok(())
    }

    fn launch(&mut self) {
        if let Err(error) = self.open() {
            eprintln!("{error:#}");
        }
    }
}

fn pixels(argb: bool) -> Vec<u8> {
    let mut image = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32_i32 {
        for x in 0..32_i32 {
            let outer = (3..=28).contains(&x)
                && (3..=28).contains(&y)
                && ((7..=24).contains(&x)
                    || (7..=24).contains(&y)
                    || (x - 16).abs() + (y - 16).abs() <= 21);
            let d = ((9..=10).contains(&x) && (8..=23).contains(&y))
                || ((11..=17).contains(&x) && matches!(y, 8 | 9 | 22 | 23))
                || ((18..=22).contains(&x) && ((x + 9 - y).abs() <= 1 || (x + y - 39).abs() <= 1))
                || ((21..=22).contains(&x) && (13..=18).contains(&y))
                || ((13..=17).contains(&x) && (15..=16).contains(&y));
            let (r, g, b, a) = if outer && d {
                (21, 24, 28, 255)
            } else if outer {
                (240, 186, 121, 255)
            } else {
                (0, 0, 0, 0)
            };
            image.extend(if argb { [a, r, g, b] } else { [r, g, b, a] });
        }
    }
    image
}

#[cfg(target_os = "linux")]
fn main() -> Result<()> {
    use ksni::{
        Tray,
        blocking::TrayMethods,
        menu::{MenuItem, StandardItem},
    };

    #[derive(Default)]
    struct App(UiProcess);

    impl Tray for App {
        fn id(&self) -> String {
            "decurseforge".into()
        }
        fn title(&self) -> String {
            "DecurseForge".into()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            vec![ksni::Icon {
                width: 32,
                height: 32,
                data: pixels(true),
            }]
        }
        fn activate(&mut self, _: i32, _: i32) {
            self.0.launch();
        }
        fn menu(&self) -> Vec<MenuItem<Self>> {
            vec![
                StandardItem {
                    label: "Open DecurseForge".into(),
                    activate: Box::new(|app: &mut Self| app.0.launch()),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Quit tray".into(),
                    activate: Box::new(|_: &mut Self| std::process::exit(0)),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    let _tray = App::default().assume_sni_available(true).spawn()?;
    loop {
        std::thread::park();
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn main() -> Result<()> {
    use tray_icon::{
        Icon, TrayIcon, TrayIconBuilder,
        menu::{Menu, MenuEvent, MenuItem},
    };
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::WindowId,
    };

    #[derive(Clone, Copy)]
    enum Event {
        Open,
        Quit,
    }

    #[derive(Default)]
    struct App {
        tray: Option<TrayIcon>,
        process: UiProcess,
        failure: Option<anyhow::Error>,
    }

    impl ApplicationHandler<Event> for App {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.tray.is_some() {
                return;
            }
            let setup = || -> Result<TrayIcon> {
                let menu = Menu::new();
                menu.append(&MenuItem::with_id("open", "Open DecurseForge", true, None))?;
                menu.append(&MenuItem::with_id("quit", "Quit tray", true, None))?;
                Ok(TrayIconBuilder::new()
                    .with_tooltip("DecurseForge")
                    .with_menu(Box::new(menu))
                    .with_icon(Icon::from_rgba(pixels(false), 32, 32)?)
                    .build()?)
            };
            match setup() {
                Ok(tray) => self.tray = Some(tray),
                Err(error) => {
                    self.failure = Some(error);
                    event_loop.exit();
                }
            }
        }

        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
            match event {
                Event::Open => self.process.launch(),
                Event::Quit => event_loop.exit(),
            }
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    let mut builder = EventLoop::<Event>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory);
    }
    let event_loop = builder.build()?;
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let _ = proxy.send_event(if event.id == "open" {
            Event::Open
        } else {
            Event::Quit
        });
    }));
    let mut app = App::default();
    event_loop.run_app(&mut app)?;
    app.failure.map_or(Ok(()), Err)
}
