//! Android activity lifecycle and assembly of the shared editor.

use std::sync::Arc;

use craft::host::{Host, Wake};
use craft::platform::clipboard::{Clipboard, MemoryClipboard};
use craft::platform::open::FileIntake;
use craft::ui::{InstallSpec, shell::embed};
use craft::window::system::NoWindows;
use winit::platform::android::activity::AndroidApp;
use wordcraft_engine::Session;
use wordcraft_ui_egui::{Services, WordApp, i18n};

use crate::{
    activity,
    files::AndroidFiles,
    hardware_modifiers::HardwareModifiers,
    keyboard::{Keyboard, KeyboardEvents},
};

pub(crate) fn run(android: AndroidApp) {
    let options = eframe::NativeOptions {
        android_app: Some(android),
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default().with_title("WordCraft"),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "WordCraft",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let wake = Wake::new(move || ctx.request_repaint());
            let activity = activity::current().ok_or_else(|| std::io::Error::other("Android activity is unavailable"))?;
            let (intake, sender) = FileIntake::new(wake.clone());
            let files = AndroidFiles::new(activity.clone(), wake.clone(), sender);
            // Feed Android events into the input pass before the shared runtime routes them.
            let keyboard_events = Keyboard::install(&cc.egui_ctx, activity, wake);
            let lang = i18n::Lang::from_pref("");
            let spec = InstallSpec::new(craft::host::target::ShellInfo::current(), Arc::new(NoWindows))
                .app_id("wordcraft")
                .clipboard(Clipboard::new(MemoryClipboard::default()));
            embed::install(&cc.egui_ctx, spec, &wordcraft_ui_egui::ui_fonts(lang)).map_err(|e| std::io::Error::other(format!("{e:?}")))?;

            let host = Host::builder(wordcraft_ui_egui::APP).i18n(i18n::catalogs()).lang(lang.craft_lang()).files(files.clone()).build();
            let mut session = Session::new(wordcraft_engine::doc::Document::new());
            session.system_region = i18n::system_region();
            let services = Services { host_document_path: Some(AndroidFiles::is_document_handle), intake: Some(intake), ..Default::default() };
            let mut app = WordApp::new(session, services).with_host(Arc::new(host));
            let doc = app.session.normal_document();
            app.session.set_document(doc);
            app.start_screen();
            files.start_external_opens()?;
            Ok(Box::new(AndroidShell { app, hardware_modifiers: HardwareModifiers::default(), _keyboard_events: keyboard_events }))
        }),
    ) {
        eprintln!("WordCraft could not start: {error:#}");
        activity::show_startup_error();
    }
}

struct AndroidShell {
    app: WordApp,
    hardware_modifiers: HardwareModifiers,
    // The wake callback owns the egui context, so the context's plugin holds a weak reference.
    _keyboard_events: Arc<KeyboardEvents>,
}

impl eframe::App for AndroidShell {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.hardware_modifiers.apply(ctx, raw);
        embed::before_input(ctx, |out| self.app.frame_input(out));
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.logic(ctx);
        embed::logic(ctx, || self.app.close_decision());
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
}
