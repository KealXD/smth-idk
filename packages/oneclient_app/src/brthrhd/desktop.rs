//! Notifications of the desktop, for when the launcher isn't in front

/// `clicked` runs on another thread
pub fn notify(title: String, body: String, clicked: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        if let Err(err) = show(&title, &body, clicked) {
            tracing::warn!("couldn't show a desktop notification: {err}");
        }
    });
}

#[cfg(target_os = "linux")]
fn show(title: &str, body: &str, clicked: impl FnOnce() + Send + 'static) -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::HashMap;
    use std::time::Duration;
    use zbus::zvariant::Value;

    const NAME: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";

    // the icon and the entry go by another name in a Flatpak
    let icon = std::env::var("FLATPAK_ID").unwrap_or_else(|_| "brthrhd-reincarnated".to_owned());
    let bus = zbus::blocking::connection::Builder::session()?.method_timeout(Duration::from_secs(10)).build()?;
    let service = zbus::blocking::Proxy::new(&bus, NAME, PATH, NAME)?;
    // before the question, so an answer can't come too early
    let mut signals = service.receive_all_signals()?;
    let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let hints = HashMap::from([("category", Value::from("im.received")), ("desktop-entry", Value::from(icon.as_str()))]);
    let id: u32 = service.call(
        "Notify",
        &(
            crate::constants::WINDOW_TITLE,
            0u32,
            icon.as_str(),
            title,
            body.as_str(),
            vec!["default", crate::i18n::t("brthrhd.desktop.open")],
            hints,
            -1i32,
        ),
    )?;
    for signal in &mut signals {
        let header = signal.header();
        match header.member().map(|m| m.as_str()) {
            Some("ActionInvoked") if signal.body().deserialize::<(u32, String)>().is_ok_and(|(n, _)| n == id) => {
                clicked();
                return Ok(());
            }
            Some("NotificationClosed") if signal.body().deserialize::<(u32, u32)>().is_ok_and(|(n, _)| n == id) => {
                return Ok(());
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(windows)]
fn show(title: &str, body: &str, clicked: impl FnOnce() + Send + 'static) -> Result<(), Box<dyn std::error::Error>> {
    use std::sync::Mutex;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::core::HSTRING;

    const ID: &str = "KealXD.BrthrhdReincarnated";

    // so Windows knows whose notifications these are, without a shortcut in the start menu
    windows_registry::CURRENT_USER
        .create(format!("Software\\Classes\\AppUserModelId\\{ID}"))?
        .set_string("DisplayName", crate::constants::WINDOW_TITLE)?;
    let safe = |text: &str| {
        let text: String = text.chars().filter(|c| !c.is_control() || *c == '\n').collect();
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    };
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        safe(title),
        safe(body)
    )))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    let clicked = Mutex::new(Some(clicked));
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        if let Some(clicked) = clicked.lock().ok().and_then(|mut c| c.take()) {
            clicked();
        }
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID))?.Show(&toast)?;
    // a click can't be told anymore once the toast is dropped
    std::thread::sleep(std::time::Duration::from_secs(120));
    drop(toast);
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn show(_: &str, _: &str, _: impl FnOnce() + Send + 'static) -> Result<(), Box<dyn std::error::Error>> {
    Ok(())
}
