use cast_ui::TrayAction;
use ksni::{menu::StandardItem, MenuItem, Tray, TrayMethods};
use tokio::sync::broadcast;

pub struct CastTray {
    events: broadcast::Sender<TrayAction>,
}

impl CastTray {
    pub async fn start(
        events: broadcast::Sender<TrayAction>,
    ) -> Result<ksni::Handle<Self>, ksni::Error> {
        Self { events }.spawn().await
    }

    fn send_action(&self, action: TrayAction) {
        if let Err(err) = self.events.send(action) {
            tracing::debug!(error = %err, "No active subscribers for tray action");
        }
    }
}

impl Tray for CastTray {
    fn id(&self) -> String {
        "cast".to_string()
    }

    fn title(&self) -> String {
        "Cast".to_string()
    }

    fn icon_name(&self) -> String {
        "system-search".to_string()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send_action(TrayAction::Show);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "Show Cast".to_string(),
                icon_name: "system-search".to_string(),
                activate: Box::new(|tray: &mut Self| tray.send_action(TrayAction::Show)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".to_string(),
                icon_name: "application-exit".to_string(),
                activate: Box::new(|tray: &mut Self| tray.send_action(TrayAction::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn activation_requests_showing_cast() {
        let (events, mut receiver) = broadcast::channel(1);
        let mut tray = CastTray { events };

        tray.activate(0, 0);

        assert!(matches!(receiver.recv().await, Ok(TrayAction::Show)));
    }
}
