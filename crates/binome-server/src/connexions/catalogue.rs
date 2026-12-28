//! Les services que Binome sait relier sans rien demander d'autre qu'un clic
//! (`docs/services-relies.md`). Tout autre service se relie par son adresse.

/// Où sont les services livrés ; remplacé dans les tests.
#[derive(Debug, Clone)]
pub struct Adresses {
    /// Qui connecte à Google.
    pub google: String,
    pub gmail: String,
    pub agenda: String,
    pub drive: String,
    pub notion: String,
}

impl Default for Adresses {
    fn default() -> Self {
        // `v1self` : sans les outils qui demandent un accord par une fenêtre que
        // les harness ne savent pas ouvrir. L'agent prépare donc un brouillon,
        // et c'est l'humain qui l'envoie.
        let google = |s: &str| format!("https://{s}mcp.googleapis.com/mcp/v1self");
        Self {
            google: "https://accounts.google.com".into(),
            gmail: google("gmail"),
            agenda: google("calendar"),
            drive: google("drive"),
            notion: "https://mcp.notion.com/mcp".into(),
        }
    }
}

/// Une partie d'un service, au choix de l'humain : un serveur MCP à elle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Partie {
    /// Son nom de serveur MCP, vu des agents.
    pub(crate) id: &'static str,
    pub(crate) nom: &'static str,
    pub(crate) url: fn(&Adresses) -> &str,
    /// Ce qu'il faut pour lire, et en plus pour écrire.
    pub(crate) lire: &'static [&'static str],
    pub(crate) ecrire: &'static [&'static str],
}

const GOOGLE: [Partie; 3] = [
    Partie {
        id: "gmail",
        nom: "Mail",
        url: |a| &a.gmail,
        lire: &["https://www.googleapis.com/auth/gmail.readonly"],
        ecrire: &[
            "https://www.googleapis.com/auth/gmail.compose",
            "https://www.googleapis.com/auth/gmail.modify",
        ],
    },
    Partie {
        id: "agenda",
        nom: "Agenda",
        url: |a| &a.agenda,
        lire: &[
            "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
            "https://www.googleapis.com/auth/calendar.events.freebusy",
            "https://www.googleapis.com/auth/calendar.events.readonly",
        ],
        ecrire: &["https://www.googleapis.com/auth/calendar.events"],
    },
    Partie {
        id: "drive",
        nom: "Drive",
        url: |a| &a.drive,
        lire: &["https://www.googleapis.com/auth/drive.readonly"],
        ecrire: &["https://www.googleapis.com/auth/drive.file"],
    },
];

const NOTION: [Partie; 1] = [Partie {
    id: "notion",
    nom: "Notion",
    url: |a| &a.notion,
    lire: &[],
    ecrire: &[],
}];

pub(crate) struct Service {
    pub(crate) id: &'static str,
    pub(crate) nom: &'static str,
    pub(crate) parties: &'static [Partie],
}

pub(crate) const SERVICES: [Service; 2] = [
    Service {
        id: "google",
        nom: "Google",
        parties: &GOOGLE,
    },
    Service {
        id: "notion",
        nom: "Notion",
        parties: &NOTION,
    },
];

/// Une connexion et un serveur que Binome tient ailleurs, et deux de ses routes.
const RESERVES: [&str; 4] = ["github", "binome", "retour", "coller"];

pub(crate) fn service(id: &str) -> Option<&'static Service> {
    SERVICES.iter().find(|s| s.id == id)
}

/// Un service ajouté par son adresse peut-il prendre cet identifiant ?
pub(crate) fn libre(id: &str) -> bool {
    !RESERVES.contains(&id)
        && SERVICES
            .iter()
            .all(|s| s.id != id && s.parties.iter().all(|p| p.id != id))
}

/// La page où Google crée, pour un compte et pour lui seul, l'identifiant qu'il
/// exige : sans vérification d'application, ni accès qui expire en sept jours.
pub(crate) fn page_google(web: bool) -> String {
    let sorte = if web { "web" } else { "desktop" };
    format!(
        "https://console.cloud.google.com/auth/overview/personal?apis=ws,wsmcp,tasksmcp&clientType={sorte}&isAgent=true"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_service_a_ses_adresses_et_ses_noms() {
        let a = Adresses::default();
        let vues: Vec<_> = SERVICES
            .iter()
            .flat_map(|s| s.parties)
            .map(|p| (p.id, (p.url)(&a)))
            .collect();
        assert_eq!(
            vues,
            [
                ("gmail", "https://gmailmcp.googleapis.com/mcp/v1self"),
                ("agenda", "https://calendarmcp.googleapis.com/mcp/v1self"),
                ("drive", "https://drivemcp.googleapis.com/mcp/v1self"),
                ("notion", "https://mcp.notion.com/mcp"),
            ]
        );
        assert_eq!(service("google").unwrap().nom, "Google");
        assert!(service("gmail").is_none());
        for pris in [
            "google", "notion", "gmail", "agenda", "drive", "github", "binome",
        ] {
            assert!(!libre(pris), "{pris}");
        }
        assert!(libre("linear"));
    }

    #[test]
    fn la_page_de_google_suit_la_sorte_d_application() {
        assert!(page_google(false).contains("clientType=desktop&"));
        assert!(page_google(true).contains("clientType=web&"));
    }
}
