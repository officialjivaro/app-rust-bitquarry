use serde::Deserialize;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ExternalAction {
    Jtorrent,
    Downloads,
    Donate,
    Proxies,
    Vpn,
}

impl ExternalAction {
    pub const fn url(self) -> &'static str {
        match self {
            Self::Jtorrent => "https://jtorrent.net/",
            Self::Downloads => "https://www.jtorrent.net/software/bitquarry/",
            Self::Donate => "https://jtorrent.net/donate",
            Self::Proxies => "https://jtorrent.net/proxies",
            Self::Vpn => "https://jtorrent.net/vpn",
        }
    }
}

pub fn open(app: &AppHandle, action: ExternalAction) -> Result<(), String> {
    app.opener()
        .open_url(action.url(), None::<String>)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::ExternalAction;

    #[test]
    fn action_urls_are_exact_https_allowlist_entries() {
        let actions = [
            ExternalAction::Jtorrent,
            ExternalAction::Downloads,
            ExternalAction::Donate,
            ExternalAction::Proxies,
            ExternalAction::Vpn,
        ];
        for action in actions {
            let parsed = url::Url::parse(action.url()).expect("allowlisted URL");
            assert_eq!(parsed.scheme(), "https");
            assert!(matches!(
                parsed.host_str(),
                Some("jtorrent.net" | "www.jtorrent.net")
            ));
            assert!(!action.url().contains('?'));
            assert!(!action.url().contains('#'));
        }
        assert_eq!(ExternalAction::Donate.url(), "https://jtorrent.net/donate");
        assert_eq!(
            ExternalAction::Downloads.url(),
            "https://www.jtorrent.net/software/bitquarry/"
        );
    }
}
