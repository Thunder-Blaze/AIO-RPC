use tokio::sync::watch;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, TranslateMessage,
};

pub fn start(quit: watch::Sender<bool>) {
    std::thread::spawn(move || {
        if run(quit).is_err() {
            tracing::warn!("system tray unavailable");
        }
    });
}
fn run(quit: watch::Sender<bool>) -> anyhow::Result<()> {
    let mut pixels = Vec::new();
    for y in 0i32..32 {
        for x in 0i32..32 {
            let bar = (x - 5).rem_euclid(6) < 4
                && (4..28).contains(&x)
                && (y - 16).abs() < if (10..22).contains(&x) { 11 } else { 6 };
            pixels.extend_from_slice(if bar {
                &[20, 32, 37, 255]
            } else if (x - 16).pow(2) + (y - 16).pow(2) < 250 {
                &[115, 235, 192, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    let menu = Menu::new();
    let open_item = MenuItem::new("Open Dashboard", true, None);
    let quit_item = MenuItem::new("Quit AIO-RPC", true, None);
    let open_id = open_item.id().clone();
    let quit_id = quit_item.id().clone();
    menu.append(&open_item)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&quit_item)?;
    let _tray = TrayIconBuilder::new()
        .with_tooltip("AIO-RPC")
        .with_icon(Icon::from_rgba(pixels, 32, 32)?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;
    let mut msg = MSG::default();
    // The tray window and its blocking Win32 message loop share this dedicated thread.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                ) {
                    super::dashboard();
                }
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id == open_id {
                    super::dashboard();
                } else if event.id == quit_id {
                    quit.send_replace(true);
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}
