use super::*;

#[derive(Default)]
pub(super) struct Route {
    pub status: BackendStatus,
    devices: Vec<AudioDeviceInfo>,
}

impl Route {
    pub fn output_id(&self) -> Option<&str> {
        self.devices
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.id.as_str())
    }

    fn desired(&self, source: &str) -> Option<&str> {
        if source.is_empty() || !self.devices.iter().any(|d| !d.is_default && d.id == source) {
            return None;
        }
        self.output_id()
            .filter(|id| !id.eq_ignore_ascii_case(source))
    }

    fn should_reopen(&self, source: &str) -> bool {
        if self.status.is_simulated || source.is_empty() {
            return false;
        }
        let desired = self.desired(source);
        if self.status.active {
            desired.is_none() || desired != self.status.active_output_id.as_deref()
        } else {
            desired.is_some()
        }
    }
}

impl Worker {
    fn publish_route(&self) {
        let _ = self.events.send(Event::BackendUpdated {
            preferred_device_id: self.config.preferred_device_id.clone(),
            status: self.route.status.clone(),
            devices: self.route.devices.clone(),
            apo_preview: format_equalizer_apo_config(&self.active),
        });
    }

    async fn switch_stream(&mut self, source: Option<String>) -> autoeq_core::Result<()> {
        if let Some(session) = self.adaptive.take() {
            self.active = session.base().clone();
            let _ = self.backend.apply_curve(&self.active).await;
            let _ = self.events.send(Event::AdaptiveUpdated(None));
        }
        self.profile = Default::default();
        self.route.status = self.backend.route_audio(source).await?;
        Ok(())
    }

    pub(super) async fn route_audio(&mut self, source: Option<String>) {
        match self.switch_stream(source.clone()).await {
            Ok(()) => {
                self.config.preferred_device_id = source.unwrap_or_default();
                self.dirty = true;
                self.flush();
                self.toast("Audio routing updated.".into(), false);
            }
            Err(err) => {
                self.route.status = self.backend.inspect_status().await.unwrap_or_default();
                self.toast(format!("Routing failed: {err}"), true);
            }
        }
        self.recalculate(true).await;
        self.publish_route();
    }

    pub(super) async fn refresh_route(&mut self, devices: Vec<AudioDeviceInfo>) {
        let Ok(status) = self.backend.inspect_status().await else {
            return;
        };
        let devices_changed = self.route.devices != devices;
        let previous = std::mem::take(&mut self.route.status);
        self.route.devices = devices;
        self.route.status = status;
        let preferred = &self.config.preferred_device_id;
        let restart = self.route.should_reopen(preferred);
        if restart {
            let source = self.route.desired(preferred).map(|_| preferred.clone());
            if let Err(e) = self.switch_stream(source).await {
                self.route.status = self.backend.inspect_status().await.unwrap_or_default();
                self.route.status.last_error = Some(format!("Retrying audio connection: {e}"));
            }
        }
        if !self.route.status.is_simulated
            && !self.config.preferred_device_id.is_empty()
            && !self.route.status.active
        {
            self.route.status.warning_message = Some(
                "Waiting for the saved source and a separate default output. Select another source or stop routing to cancel.".into()
            );
        }
        if devices_changed || previous != self.route.status || restart {
            self.recalculate(true).await;
            self.publish_route();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn device(id: &str, is_default: bool) -> AudioDeviceInfo {
        AudioDeviceInfo {
            id: id.into(),
            name: id.into(),
            sample_rate_hz: 48000,
            channels: 2,
            is_default,
            apo_hooked: false,
        }
    }
    #[test]
    fn follows_default_without_reopening_a_healthy_stream_or_feedback() {
        let mut r = Route {
            devices: vec![device("monitor", false), device("headset", true)],
            ..Default::default()
        };
        assert!(r.should_reopen("monitor"));
        assert!(!r.should_reopen("") && !r.should_reopen("missing"));
        r.status.active = true;
        r.status.active_output_id = Some("headset".into());
        assert!(!r.should_reopen("monitor"));
        r.devices[1] = device("speakers", true);
        assert!(r.should_reopen("monitor"));
        assert_eq!(r.desired("monitor"), Some("speakers"));
        r.devices = vec![device("monitor", true)];
        assert!(r.should_reopen("monitor"));
        assert!(r.desired("monitor").is_none());
        r.status.active = false;
        assert!(!r.should_reopen("monitor"));
        r.devices = vec![device("monitor", false), device("headset", true)];
        assert!(r.should_reopen("monitor"));
        r.status.is_simulated = true;
        assert!(!r.should_reopen("monitor"));
    }
}
