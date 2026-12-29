//! T8-Lan zonder venster, voor proeven die een echte hoofddraad of berichten aan het venster nodig hebben.

use crate::network::{dhcp, hotspot};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Duration;
use tauri::utils::config::AppDirectoriesOverride;
use tauri::AppHandle;

/// Een voor alle proeven samen; stopt met het proefprogramma. De instellingen staan in een eigen
/// tijdelijke map, dus nooit die van de gebruiker.
pub fn app() -> AppHandle {
    static APP: OnceLock<AppHandle> = OnceLock::new();
    APP.get_or_init(|| {
        let (ready, wait) = mpsc::channel();
        std::thread::spawn(move || {
            let mut context = crate::context();
            let settings = std::env::temp_dir().join(format!("t8-lan-proef-{}", crate::util::pseudo_uuid()));
            let config = &mut context.config_mut().app;
            config.windows.clear();
            config.app_directories_override = Some(AppDirectoriesOverride::Root(settings));
            let app = tauri::Builder::default()
                .any_thread()
                .plugin(tauri_plugin_global_shortcut::Builder::new().build())
                .manage(Arc::new(dhcp::DhcpServer::default()))
                .manage(Arc::new(hotspot::Hotspot::new()))
                .build(context)
                .expect("het proefprogramma start niet");
            let _ = ready.send(app.handle().clone());
            app.run(|_, _| {});
        });
        wait.recv_timeout(Duration::from_secs(60)).expect("het proefprogramma start niet")
    })
    .clone()
}
