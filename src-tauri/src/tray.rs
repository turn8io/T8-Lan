use crate::settings::{self, Settings};
use crate::{switching, text};
use std::sync::Mutex;
use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    utils::platform::WINDOWS_APP_ICON_RESOURCE_ID,
    AppHandle, Manager,
};
use windows::core::w;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SM_CXSMICON};

pub const TRAY_ID: &str = "main";

/// Verbindingskwaliteit zoals de stip op het tray-icoon die toont.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkState {
    /// Groen: pings komen vlot terug.
    Online,
    /// Oranje: recent een gemiste of trage ping; de verbinding is wisselvallig.
    Unstable,
    /// Rood: meerdere gemiste pings op rij.
    Offline,
}

/// Laatst gezette stip en maat, zodat we het icoon alleen vervangen als de status of de
/// schaal van het scherm wisselt (elke `set_icon` laat het tray-icoon even knipperen).
static LAST_BADGE: Mutex<Option<(LinkState, u32)>> = Mutex::new(None);

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let initial_settings = settings::load(app).unwrap_or_default();
    let menu = build_menu(app, &initial_settings)?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(tray_icon(tray_icon_size())?)
        .tooltip("T8-Lan")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(handle_menu_event)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = event
            {
                show_main(tray.app_handle(), Some((position.x, position.y)));
            }
        })
        .build(app)?;

    Ok(())
}

pub fn rebuild(app: &AppHandle) -> tauri::Result<()> {
    let settings = settings::load(app).unwrap_or_default();
    let menu = build_menu(app, &settings)?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(menu))?;
    }
    Ok(())
}

pub fn update_tooltip(app: &AppHandle, text: &str) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        // Windows kapt tooltips af op 127 tekens; netjes zelf inkorten.
        let text: String = text.chars().take(120).collect();
        let _ = tray.set_tooltip(Some(text));
    }
}

/// De maat in pixels waarop de taakbalk nu iconen toont: 16 bij 100%, 20 bij 125%, 24 bij 150%.
fn tray_icon_size() -> u32 {
    // SAFETY: gewone Win32-vragen zonder geheugen van ons; een ontbrekende taakbalk geeft een fout of 0.
    let size = unsafe {
        let dpi = FindWindowW(w!("Shell_TrayWnd"), None).map_or(0, |bar| GetDpiForWindow(bar));
        GetSystemMetricsForDpi(SM_CXSMICON, if dpi == 0 { 96 } else { dpi })
    };
    u32::try_from(size).ok().filter(|s| *s > 0).unwrap_or(16)
}

/// Het programma-icoon in precies deze maat. Elke maat in icon.ico is apart getekend; een
/// groter plaatje door Windows laten verkleinen maakt het wazig.
fn tray_icon(size: u32) -> tauri::Result<Image<'static>> {
    Image::from_icon_resource(WINDOWS_APP_ICON_RESOURCE_ID, size, size)
}

/// Teken een groene (online), oranje (wisselvallig) of rode (offline) stip rechtsonder op
/// het tray-icoon. Zo is de verbindingskwaliteit altijd zichtbaar in de taakbalk, zonder
/// te hoeven hoveren.
pub fn set_link_badge(app: &AppHandle, state: LinkState) {
    let size = tray_icon_size();
    if let Ok(mut last) = LAST_BADGE.lock() {
        if *last == Some((state, size)) {
            return;
        }
        *last = Some((state, size));
    }
    let Ok(base) = tray_icon(size) else {
        return;
    };
    let (w, h) = (base.width(), base.height());
    let mut rgba = base.rgba().to_vec();
    let color = match state {
        LinkState::Online => (74, 222, 128),
        LinkState::Unstable => (245, 158, 11),
        LinkState::Offline => (239, 68, 68),
    };
    draw_badge(&mut rgba, w, h, color);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_icon(Some(Image::new(&rgba, w, h)));
    }
}

/// Gevulde cirkel met donkere rand, rechtsonder in de hoek. Met rand 31% van de icoonmaat
/// (keuze van 26-12-2026), op hele pixels en minstens 5: kleiner is de kleur niet te
/// zien. Eenvoudige anti-aliasing op afstand tot de rand.
fn draw_badge(rgba: &mut [u8], w: u32, h: u32, color: (u8, u8, u8)) {
    let size = w.min(h) as f32;
    let outer = (size * 0.31).round().max(5.0) / 2.0;
    let inner = outer - (size * 0.04).max(1.0);
    let (cx, cy) = (w as f32 - outer, h as f32 - outer);
    let coverage = |d: f32| (d + 0.5).clamp(0.0, 1.0);

    for y in 0..h {
        for x in 0..w {
            let dist = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let i = ((y * w + x) * 4) as usize;
            blend(&mut rgba[i..i + 4], (16, 16, 18), coverage(outer - dist));
            blend(&mut rgba[i..i + 4], color, coverage(inner - dist));
        }
    }
}

fn blend(px: &mut [u8], (r, g, b): (u8, u8, u8), alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let mix = |dst: u8, src: u8| ((src as f32) * alpha + (dst as f32) * (1.0 - alpha)).round() as u8;
    // Tegen een (deels) transparante achtergrond moet de stip zelf dekkend zijn.
    let dst_a = px[3] as f32 / 255.0;
    let out_a = alpha + dst_a * (1.0 - alpha);
    if out_a <= 0.0 {
        return;
    }
    let comp = |dst: u8, src: u8| {
        (((src as f32) * alpha + (dst as f32) * dst_a * (1.0 - alpha)) / out_a).round() as u8
    };
    if dst_a >= 0.999 {
        px[0] = mix(px[0], r);
        px[1] = mix(px[1], g);
        px[2] = mix(px[2], b);
    } else {
        px[0] = comp(px[0], r);
        px[1] = comp(px[1], g);
        px[2] = comp(px[2], b);
    }
    px[3] = (out_a * 255.0).round() as u8;
}

/// Menuteksten van het tray-menu in de zes UI-talen: (naar DHCP, statisch zetten, open,
/// afsluiten). Volgt `settings.language`; "auto" = Windows-weergavetaal.
fn menu_labels(lang: &str) -> [&'static str; 4] {
    match lang {
        "nl" => ["Schakel naar DHCP", "Statisch IP", "Open T8-Lan", "Afsluiten"],
        "de" => ["Zu DHCP wechseln", "Statische IP", "T8-Lan öffnen", "Beenden"],
        "fr" => ["Passer en DHCP", "IP statique", "Ouvrir T8-Lan", "Quitter"],
        "it" => ["Passa a DHCP", "IP statico", "Apri T8-Lan", "Esci"],
        "es" => ["Cambiar a DHCP", "IP estática", "Abrir T8-Lan", "Salir"],
        _ => ["Switch to DHCP", "Set static", "Open T8-Lan", "Quit"],
    }
}

fn build_menu(app: &AppHandle, settings: &Settings) -> tauri::Result<Menu<tauri::Wry>> {
    let [l_dhcp, l_static, l_open, l_quit] = menu_labels(text::effective_lang(&settings.language));
    let dhcp_item = MenuItem::with_id(app, "dhcp", l_dhcp, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let open_item = MenuItem::with_id(app, "open", l_open, true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", l_quit, true, None::<&str>)?;

    let mut items: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = vec![&dhcp_item, &separator];

    let mut recent_items: Vec<MenuItem<tauri::Wry>> = Vec::new();
    if let Some(adapter_ref) = &settings.selected_adapter {
        if let Some(recents) = settings.recent_ips_by_adapter.get(&adapter_ref.friendly_name) {
            for recent in recents.iter().take(5) {
                let label = match &recent.label {
                    Some(l) if !l.is_empty() => format!("{l_static} {} - {}", recent.ip, l),
                    _ => format!("{l_static} {}", recent.ip),
                };
                let id = format!("recent::{}", recent.ip);
                recent_items.push(MenuItem::with_id(app, &id, label, true, None::<&str>)?);
            }
        }
    }
    for r in &recent_items {
        items.push(r);
    }
    if !recent_items.is_empty() {
        items.push(&separator);
    }

    items.push(&open_item);
    items.push(&separator);
    items.push(&quit_item);

    Menu::with_items(app, &items)
}

fn handle_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    let id = event.id.as_ref().to_string();
    match id.as_str() {
        "open" => show_main(app, None),
        "quit" => app.exit(0),
        "dhcp" => {
            if let Some(name) = switching::selected_adapter_name(app) {
                let app = app.clone();
                std::thread::spawn(move || switching::do_dhcp(&app, &name, "tray"));
            } else {
                update_tooltip(app, &format!("T8-Lan: {}", switching::no_card_chosen()));
            }
        }
        s if s.starts_with("recent::") => {
            let ip = s.trim_start_matches("recent::").to_string();
            if let Some(name) = switching::selected_adapter_name(app) {
                let app = app.clone();
                std::thread::spawn(move || switching::do_static(&app, &name, &ip, "tray"));
            }
        }
        _ => {}
    }
}

/// Toon het hoofdvenster. Een verborgen venster opent altijd in de compacte standaardmaat
/// op de onthouden positie (of bij de tray-klik); een al zichtbaar venster krijgt alleen
/// focus, zodat een handmatig vergroot venster niet terugspringt.
pub fn show_main(app: &AppHandle, click_at: Option<(f64, f64)>) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(false);
        if !visible {
            let saved = settings::load(app).ok().and_then(|s| s.window);
            crate::window::reset_size(&window);
            match (saved, click_at) {
                // Returning user: restore the remembered position.
                (Some(pos), _) => crate::window::position_initial(&window, Some(&pos)),
                // First time: open near the tray click.
                (None, Some((x, y))) => crate::window::position_near_point(&window, x, y),
                (None, None) => {}
            }
        }
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::draw_badge;

    /// Op 16 pixels: een stip van 5 bij 5 in de hoek, met een volle kern in de statuskleur,
    /// en de rest van het icoon onaangeroerd.
    #[test]
    fn badge_stays_small_and_visible_on_16_pixels() {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        draw_badge(&mut rgba, 16, 16, (74, 222, 128));
        let pixel = |x: usize, y: usize| &rgba[(y * 16 + x) * 4..][..4];
        assert_eq!(pixel(13, 13), [74, 222, 128, 255]);
        for y in 0..16 {
            for x in 0..16 {
                let inside = x >= 11 && y >= 11;
                assert_eq!(pixel(x, y)[3] > 0, inside, "pixel {x},{y}");
            }
        }
    }
}
