use ksni::{Tray, TrayMethods};
use tokio::sync::watch;
struct Indicator(watch::Sender<bool>);
impl Tray for Indicator {
    fn id(&self) -> String {
        "aio-rpc".into()
    }
    fn title(&self) -> String {
        "AIO-RPC".into()
    }
    fn icon_name(&self) -> String {
        "audio-card".into()
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        super::dashboard();
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        vec![
            ksni::menu::StandardItem {
                label: "Open Dashboard".into(),
                activate: Box::new(|_| super::dashboard()),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            ksni::menu::StandardItem {
                label: "Quit AIO-RPC".into(),
                activate: Box::new(|this: &mut Self| {
                    this.0.send_replace(true);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}
pub fn start(quit: watch::Sender<bool>) {
    tokio::spawn(async move {
        if let Ok(_handle) = Indicator(quit).spawn().await {
            std::future::pending::<()>().await;
        } else {
            tracing::warn!("system tray unavailable");
        }
    });
}
