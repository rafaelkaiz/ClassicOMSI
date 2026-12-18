use omsi_remote::firewall::{FirewallState, Opening};

pub(crate) static ONLINE: Opening = Opening::new(
    "online play",
    "ClassicOMSI online play, allowed from the game",
    "UDP",
    "Any",
    Some((
        omsi_net::DEFAULT_PORT,
        omsi_net::DEFAULT_PORT + omsi_net::PORT_RANGE - 1,
    )),
);

const BLOCKED: &str =
    "The Windows firewall keeps other players out: allow ClassicOMSI in Esc, Multiplayer.";
const SETTING: &str = "A rule or setting of the Windows firewall keeps other players out. Change it in the Windows firewall settings.";
const MAC: &str = "The macOS firewall keeps other players out: allow ClassicOMSI in System Settings, Network, Firewall, Options.";
const FIREWALLD: &str = "The firewall keeps other players out. Open the game's ports with: sudo firewall-cmd --permanent --add-port=27015-27024/udp && sudo firewall-cmd --reload";
const UFW: &str = "The ufw firewall is on. If nobody can join, open the game's ports with: sudo ufw allow 27015:27024/udp";

pub(crate) fn warning(state: FirewallState) -> Option<&'static str> {
    match state {
        FirewallState::Blocked => Some(BLOCKED),
        FirewallState::Setting => Some(SETTING),
        FirewallState::MacBlocked => Some(MAC),
        FirewallState::Firewalld => Some(FIREWALLD),
        FirewallState::Ufw => Some(UFW),
        _ => None,
    }
}

pub(crate) fn hosted_port(lan: &omsi_net::LanSession) -> Option<u16> {
    (lan.role == omsi_net::Role::Host)
        .then(|| lan.local_addr().map(|a| a.port()))
        .flatten()
}

pub(crate) fn watch(lan: &mut omsi_net::LanSession, checked: &mut Option<u16>) {
    let Some(port) = hosted_port(lan) else {
        return;
    };
    if *checked != Some(port) {
        *checked = Some(port);
        ONLINE.check("", port);
    }
    let line = warning(ONLINE.state());
    let ours = [BLOCKED, SETTING, MAC, FIREWALLD, UFW];
    if lan.warnings.first().map(String::as_str) != line {
        lan.warnings.retain(|w| !ours.contains(&w.as_str()));
        if let Some(line) = line {
            lan.warnings.insert(0, line.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_online_rule_covers_every_port_a_session_may_take() {
        assert_eq!(ONLINE.ports(27019), (27015, 27024));
        assert_eq!(
            omsi_net::DEFAULT_PORT + omsi_net::PORT_RANGE - 1,
            27024,
            "the Linux commands in the warnings name 27015-27024"
        );
    }

    #[test]
    fn only_a_firewall_in_the_way_is_a_warning() {
        assert_eq!(warning(FirewallState::Open), None);
        assert_eq!(warning(FirewallState::Unknown), None);
        assert_eq!(warning(FirewallState::Asking), None);
        assert_eq!(warning(FirewallState::Blocked), Some(BLOCKED));
        assert_eq!(warning(FirewallState::Ufw), Some(UFW));
    }
}
