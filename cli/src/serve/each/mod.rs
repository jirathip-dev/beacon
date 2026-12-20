mod checks;
mod grafana;
mod hosts;
mod probes;
mod services;

use super::hub::{Hub, Loaded};
use std::thread::Scope;

/// Starts the parts that run again for each valid config.
pub fn start<'s>(s: &'s Scope<'s, '_>, hub: &'s Hub, config: &Loaded) {
    checks::start(s, hub, config);
    grafana::start(s, hub, config);
    hosts::start(s, hub, config);
    probes::start(s, hub, config);
    services::start(s, hub, config);
}
