//! Ce que les agents dépensent, tour par tour, et les limites de leurs
//! abonnements (voir `docs/couts.md`). Un seul fichier pour toute
//! l'application : une dépense reste comptée quand son projet est supprimé.

use binome_langue::{texte, tr};
use rusqlite::{Connection, TransactionBehavior, params, params_from_iter};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::heritage::{Borne, Overrides};
use crate::settings::Settings;
use crate::{Result, Store};

const FICHIER: &str = "consommation.sqlite";

/// La dépense d'un tour.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tour {
    pub projet: String,
    pub projet_nom: String,
    pub agent: String,
    pub agent_nom: String,
    pub harness: String,
    /// Vide : celui du harness, qui ne l'a pas nommé.
    pub modele: String,
    /// Sans ceux du cache, lus ou écrits.
    pub entree: u64,
    pub sortie: u64,
    /// Relus depuis le cache : montrés, jamais comptés dans un budget.
    pub cache: u64,
    /// Écrits dans le cache : une somme les compte dans l'entrée.
    pub cache_ecrit: u64,
    /// Le harness n'a rien annoncé : les jetons viennent de la longueur du
    /// texte échangé.
    pub estime: bool,
    /// En millionièmes de dollar ; `None` : le harness ne le dit pas.
    pub cout: Option<u64>,
    pub duree_ms: u64,
}

/// Une somme de tours.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Somme {
    pub tours: u64,
    /// Écritures de cache comprises.
    pub entree: u64,
    pub sortie: u64,
    pub cache: u64,
    /// Des tours dont les jetons sont estimés.
    pub estimes: u64,
    /// En millionièmes de dollar.
    pub cout: u64,
    /// Des tours dont le coût n'est pas connu.
    pub sans_cout: u64,
    pub duree_ms: u64,
}

impl Somme {
    /// Les jetons que compte un budget.
    pub fn jetons(&self) -> u64 {
        self.entree + self.sortie
    }
}

/// Une ligne de la carte : un agent et le modèle qu'il a utilisé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ligne {
    pub projet: String,
    pub projet_nom: String,
    pub agent: String,
    pub agent_nom: String,
    pub harness: String,
    pub modele: String,
    #[serde(flatten)]
    pub somme: Somme,
}

/// Les jetons d'un tour moyen, pour un harness et un modèle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moyenne {
    pub harness: String,
    pub modele: String,
    /// Sur combien de tours.
    pub tours: u64,
    pub entree: u64,
    pub sortie: u64,
    pub cache: u64,
    pub cache_ecrit: u64,
}

/// Ce dont on compte la dépense.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Portee<'a> {
    Application,
    Projet(&'a str),
    /// Le projet, puis l'agent.
    Agent(&'a str, &'a str),
}

impl Portee<'_> {
    fn cle(&self) -> String {
        match self {
            Portee::Application => "application".into(),
            Portee::Projet(p) => format!("projet:{p}"),
            Portee::Agent(p, a) => format!("agent:{p}:{a}"),
        }
    }

    /// La condition SQL, et ses valeurs.
    fn condition(&self) -> (&'static str, Vec<String>) {
        match self {
            Portee::Application => ("1", vec![]),
            Portee::Projet(p) => ("projet = ?", vec![p.to_string()]),
            Portee::Agent(p, a) => (
                "projet = ? AND agent = ?",
                vec![p.to_string(), a.to_string()],
            ),
        }
    }
}

const SOMME: &str = "COUNT(*), COALESCE(SUM(entree), 0), COALESCE(SUM(sortie), 0),
    COALESCE(SUM(cache), 0), COALESCE(SUM(estime), 0), COALESCE(SUM(cout), 0),
    COUNT(*) - COUNT(cout), COALESCE(SUM(duree_ms), 0)";

/// Les huit colonnes de [`SOMME`], à partir de `i`.
fn somme(r: &rusqlite::Row, i: usize) -> rusqlite::Result<Somme> {
    let n = |k: usize| r.get::<_, i64>(i + k).map(|n| n.max(0) as u64);
    Ok(Somme {
        tours: n(0)?,
        entree: n(1)?,
        sortie: n(2)?,
        cache: n(3)?,
        estimes: n(4)?,
        cout: n(5)?,
        sans_cout: n(6)?,
        duree_ms: n(7)?,
    })
}

/// Les millisecondes depuis 1970.
fn ms(t: OffsetDateTime) -> i64 {
    (t.unix_timestamp_nanos() / 1_000_000) as i64
}

pub struct Conso {
    conn: Connection,
}

impl Store {
    pub fn conso(&self) -> Result<Conso> {
        let mut conn = Connection::open(self.root().join(FICHIER))?;
        // Chaque projet écrit par sa propre connexion.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS tours (
                 le         INTEGER NOT NULL,
                 projet     TEXT NOT NULL,
                 projet_nom TEXT NOT NULL,
                 agent      TEXT NOT NULL,
                 agent_nom  TEXT NOT NULL,
                 harness    TEXT NOT NULL,
                 modele     TEXT NOT NULL,
                 entree     INTEGER NOT NULL,
                 sortie     INTEGER NOT NULL,
                 cache      INTEGER NOT NULL,
                 estime     INTEGER NOT NULL,
                 cout       INTEGER,
                 duree_ms   INTEGER NOT NULL,
                 -- La part de `entree` écrite dans le cache ; NULL : un tour
                 -- d'avant cette colonne, on ne sait pas.
                 cache_ecrit INTEGER
             );
             CREATE INDEX IF NOT EXISTS tours_du_projet ON tours (projet, agent, le);
             CREATE INDEX IF NOT EXISTS tours_par_date ON tours (le);
             CREATE TABLE IF NOT EXISTS relances (
                 portee TEXT PRIMARY KEY,
                 le     INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS limites (
                 harness TEXT PRIMARY KEY,
                 le      INTEGER NOT NULL,
                 json    TEXT NOT NULL
             );",
        )?;
        if !a_cache_ecrit(&conn)? {
            convertir(&mut conn)?;
        }
        Ok(Conso { conn })
    }
}

fn a_cache_ecrit(conn: &Connection) -> Result<bool> {
    let vue = "SELECT COUNT(*) FROM pragma_table_info('tours') WHERE name = 'cache_ecrit'";
    Ok(conn.query_row(vue, [], |r| r.get::<_, i64>(0))? == 1)
}

/// Ajoute `cache_ecrit` à une base d'avant. Chaque projet ouvre la base de son
/// côté : la colonne se cherche de nouveau une fois le verrou pris.
fn convertir(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !a_cache_ecrit(&tx)? {
        tx.execute("ALTER TABLE tours ADD COLUMN cache_ecrit INTEGER", [])?;
    }
    Ok(tx.commit()?)
}

impl Conso {
    pub fn ajouter(&self, t: &Tour, le: OffsetDateTime) -> Result<()> {
        self.conn.execute(
            "INSERT INTO tours (le, projet, projet_nom, agent, agent_nom, harness, modele,
                 entree, sortie, cache, estime, cout, duree_ms, cache_ecrit)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                ms(le),
                t.projet,
                t.projet_nom,
                t.agent,
                t.agent_nom,
                t.harness,
                t.modele,
                t.entree.saturating_add(t.cache_ecrit) as i64,
                t.sortie as i64,
                t.cache as i64,
                t.estime,
                t.cout.map(|c| c as i64),
                t.duree_ms as i64,
                t.cache_ecrit as i64
            ],
        )?;
        Ok(())
    }

    /// Ce qui a été dépensé après `depuis` ; `None` : depuis toujours.
    pub fn somme(&self, portee: Portee, depuis: Option<OffsetDateTime>) -> Result<Somme> {
        let (condition, valeurs) = portee.condition();
        let depuis = depuis.map_or(i64::MIN, ms);
        Ok(self.conn.query_row(
            &format!("SELECT {SOMME} FROM tours WHERE {condition} AND le > {depuis}"),
            params_from_iter(valeurs),
            |r| somme(r, 0),
        )?)
    }

    /// Une ligne par agent et par modèle, la plus chère d'abord ; un agent
    /// porte son dernier nom.
    pub fn lignes(&self, portee: Portee, depuis: Option<OffsetDateTime>) -> Result<Vec<Ligne>> {
        let (condition, valeurs) = portee.condition();
        let depuis = depuis.map_or(i64::MIN, ms);
        let mut stmt = self.conn.prepare(&format!(
            "SELECT projet, agent, harness, modele,
                 (SELECT projet_nom FROM tours d WHERE d.projet = t.projet
                  ORDER BY le DESC, rowid DESC LIMIT 1),
                 (SELECT agent_nom FROM tours d WHERE d.projet = t.projet AND d.agent = t.agent
                  ORDER BY le DESC, rowid DESC LIMIT 1),
                 {SOMME}
             FROM tours t WHERE {condition} AND le > {depuis}
             GROUP BY projet, agent, harness, modele
             ORDER BY COALESCE(SUM(cout), 0) DESC, SUM(entree + sortie) DESC, MIN(rowid)"
        ))?;
        let lignes = stmt.query_map(params_from_iter(valeurs), |r| {
            Ok(Ligne {
                projet: r.get(0)?,
                agent: r.get(1)?,
                harness: r.get(2)?,
                modele: r.get(3)?,
                projet_nom: r.get(4)?,
                agent_nom: r.get(5)?,
                somme: somme(r, 6)?,
            })
        })?;
        Ok(lignes.collect::<Result<_, _>>()?)
    }

    /// Le tour moyen de chaque modèle, tous projets confondus. Un tour estimé
    /// n'y compte pas, ni un tour dont on ne connaît pas les écritures de cache.
    pub fn moyennes(&self) -> Result<Vec<Moyenne>> {
        let mut stmt = self.conn.prepare(
            "SELECT harness, modele, COUNT(*),
                 CAST(ROUND(AVG(entree - cache_ecrit)) AS INTEGER),
                 CAST(ROUND(AVG(sortie)) AS INTEGER),
                 CAST(ROUND(AVG(cache)) AS INTEGER),
                 CAST(ROUND(AVG(cache_ecrit)) AS INTEGER)
             FROM tours WHERE estime = 0 AND cache_ecrit IS NOT NULL
             GROUP BY harness, modele ORDER BY harness, modele",
        )?;
        let moyennes = stmt.query_map([], |r| {
            let n = |i: usize| r.get::<_, i64>(i).map(|n| n.max(0) as u64);
            Ok(Moyenne {
                harness: r.get(0)?,
                modele: r.get(1)?,
                tours: n(2)?,
                entree: n(3)?,
                sortie: n(4)?,
                cache: n(5)?,
                cache_ecrit: n(6)?,
            })
        })?;
        Ok(moyennes.collect::<Result<_, _>>()?)
    }

    /// Le budget repart de zéro à `le`.
    pub fn relancer(&self, portee: Portee, le: OffsetDateTime) -> Result<()> {
        self.marquer(&portee.cle(), le)
    }

    fn marquer(&self, cle: &str, le: OffsetDateTime) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO relances (portee, le) VALUES (?1, ?2)",
            params![cle, ms(le)],
        )?;
        Ok(())
    }

    /// La dernière relance du budget.
    pub fn relance(&self, portee: Portee) -> Result<Option<OffsetDateTime>> {
        self.marque(&portee.cle())
    }

    fn marque(&self, cle: &str) -> Result<Option<OffsetDateTime>> {
        let mut stmt = self
            .conn
            .prepare("SELECT le FROM relances WHERE portee = ?1")?;
        let mut lignes = stmt.query_map(params![cle], |r| r.get::<_, i64>(0))?;
        Ok(lignes.next().transpose()?.and_then(date))
    }

    /// L'humain fait travailler un agent malgré le mode économie, jusque-là.
    pub fn suspendre_economie(
        &self,
        projet: &str,
        agent: &str,
        jusqua: OffsetDateTime,
    ) -> Result<()> {
        self.marquer(&format!("economie:{projet}:{agent}"), jusqua)
    }

    pub fn economie_suspendue(&self, projet: &str, agent: &str) -> Result<Option<OffsetDateTime>> {
        self.marque(&format!("economie:{projet}:{agent}"))
    }

    /// Garde les limites qu'un harness vient d'annoncer (en JSON).
    pub fn garder_limites(&self, harness: &str, json: &str, le: OffsetDateTime) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO limites (harness, le, json) VALUES (?1, ?2, ?3)",
            params![harness, ms(le), json],
        )?;
        Ok(())
    }

    /// Les dernières limites annoncées : le harness, quand, et le JSON.
    pub fn limites(&self) -> Result<Vec<(String, OffsetDateTime, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT harness, le, json FROM limites ORDER BY harness")?;
        let lignes = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(lignes
            .into_iter()
            .filter_map(|(h, le, json)| Some((h, date(le)?, json)))
            .collect())
    }
}

fn date(ms: i64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000).ok()
}

/// Sur combien de temps un budget compte.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Periode {
    /// Les 24 dernières heures.
    Day,
    /// Les 7 derniers jours.
    Week,
    /// Les 30 derniers jours.
    #[default]
    Month,
    /// Depuis le début.
    Total,
}

impl Periode {
    /// Le début de la période qui finit à `fin`.
    pub fn debut(self, fin: OffsetDateTime) -> Option<OffsetDateTime> {
        let jours = match self {
            Periode::Day => 1,
            Periode::Week => 7,
            Periode::Month => 30,
            Periode::Total => return None,
        };
        fin.checked_sub(time::Duration::days(jours))
    }
}

/// Ce que l'application, un projet ou un agent peut dépenser. Chaque niveau a
/// le sien, et tous s'appliquent. Vide : aucun plafond.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Budget {
    /// En centimes de dollar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cents: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// Le temps de travail des agents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u64>,
    pub period: Periode,
}

/// Le plafond atteint, et par quoi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plafond {
    /// Dépensé (en millionièmes de dollar), puis le plafond en centimes.
    Cout(u64, u64),
    Jetons(u64, u64),
    /// En minutes.
    Duree(u64, u64),
}

impl Budget {
    pub fn est_vide(&self) -> bool {
        self.cents.is_none() && self.tokens.is_none() && self.minutes.is_none()
    }

    pub fn valider(&self) -> Result<(), String> {
        const MAX: u64 = 1_000_000_000_000;
        for n in [self.cents, self.tokens, self.minutes]
            .into_iter()
            .flatten()
        {
            if !(1..=MAX).contains(&n) {
                return Err(tr!("un plafond de budget est plus grand que zéro").into());
            }
        }
        Ok(())
    }

    /// Le premier plafond que cette dépense atteint.
    pub fn atteint(&self, s: &Somme) -> Option<Plafond> {
        let minutes = s.duree_ms / 60_000;
        let cout = self
            .cents
            .filter(|c| s.cout >= c * 10_000)
            .map(|c| Plafond::Cout(s.cout, c));
        let jetons = self
            .tokens
            .filter(|t| s.jetons() >= *t)
            .map(|t| Plafond::Jetons(s.jetons(), t));
        let duree = self
            .minutes
            .filter(|m| minutes >= *m)
            .map(|m| Plafond::Duree(minutes, m));
        cout.or(jetons).or(duree)
    }
}

impl Conso {
    /// Ce qui compte dans ce budget : sa période, ou depuis sa relance si elle
    /// est plus récente.
    pub fn du_budget(&self, portee: Portee, b: &Budget, fin: OffsetDateTime) -> Result<Somme> {
        // `None`, « depuis toujours », est plus petit que toute date.
        self.somme(portee, b.period.debut(fin).max(self.relance(portee)?))
    }
}

pub const COST_ALERT: Borne = Borne {
    quoi: texte!("le montant qui prévient (en centimes)"),
    defaut: 100,
    min: 0,
    max: 100_000_000,
};
/// Éteint tant que l'humain ne choisit pas de seuil.
pub const ECONOMY_AT: Borne = Borne {
    quoi: texte!("le seuil du mode économie (en %)"),
    defaut: 0,
    min: 0,
    max: 100,
};

/// Vérifie ces réglages au niveau de l'application.
pub fn validate(s: &Settings) -> Result<(), String> {
    s.budget.valider()?;
    COST_ALERT.verifier(s.cost_alert)?;
    ECONOMY_AT.verifier(s.economy_at)
}

/// Vérifie ces réglages remplacés par un projet ou un agent.
pub fn validate_remplaces(o: &Overrides) -> Result<(), String> {
    o.budget.unwrap_or_default().valider()?;
    ECONOMY_AT.verifier(o.economy_at.unwrap_or(ECONOMY_AT.defaut))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    const LE: OffsetDateTime = datetime!(2026-12-26 10:00 UTC);

    fn tour(projet: &str, agent: &str, modele: &str, cout: Option<u64>) -> Tour {
        Tour {
            projet: projet.into(),
            projet_nom: format!("Projet {projet}"),
            agent: agent.into(),
            agent_nom: format!("Agent {agent}"),
            harness: "claude".into(),
            modele: modele.into(),
            entree: 100,
            sortie: 10,
            cache: 5000,
            cout,
            duree_ms: 30_000,
            ..Tour::default()
        }
    }

    fn conso() -> (tempfile::TempDir, Store, Conso) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let c = store.conso().unwrap();
        (dir, store, c)
    }

    #[test]
    fn a_sum_follows_its_scope_and_its_start() {
        let (_dir, store, c) = conso();
        assert_eq!(
            c.somme(Portee::Application, None).unwrap(),
            Somme::default()
        );
        let heure = time::Duration::hours(1);
        c.ajouter(&tour("p", "a", "x", Some(5)), LE - heure)
            .unwrap();
        c.ajouter(
            &Tour {
                estime: true,
                ..tour("p", "b", "x", None)
            },
            LE,
        )
        .unwrap();
        c.ajouter(&tour("q", "a", "x", Some(7)), LE).unwrap();
        // Une autre connexion voit tout, et des projets se listent encore.
        let c = store.conso().unwrap();
        assert_eq!(store.list_projects().unwrap(), vec![]);
        let cout = |p, d| c.somme(p, d).unwrap().cout;
        assert_eq!(cout(Portee::Application, None), 12);
        assert_eq!(cout(Portee::Projet("p"), None), 5);
        assert_eq!(cout(Portee::Agent("q", "a"), None), 7);
        assert_eq!(cout(Portee::Agent("p", "b"), None), 0);
        assert_eq!(cout(Portee::Application, Some(LE - heure)), 7);
        assert_eq!(cout(Portee::Application, Some(LE)), 0);
        assert_eq!(
            c.somme(Portee::Projet("p"), None).unwrap(),
            Somme {
                tours: 2,
                entree: 200,
                sortie: 20,
                cache: 10_000,
                estimes: 1,
                cout: 5,
                sans_cout: 1,
                duree_ms: 60_000,
            }
        );
        assert_eq!(c.somme(Portee::Projet("p"), None).unwrap().jetons(), 220);
    }

    #[test]
    fn cache_writes_count_as_input_everywhere_money_is_watched() {
        let (_dir, _store, c) = conso();
        let t = Tour {
            cache_ecrit: 40,
            ..tour("p", "a", "x", None)
        };
        c.ajouter(&t, LE).unwrap();
        let s = c.somme(Portee::Application, None).unwrap();
        assert_eq!((s.entree, s.cache, s.jetons()), (140, 5000, 150));
        let lignes = c.lignes(Portee::Application, None).unwrap();
        assert_eq!(lignes[0].somme, s);
        // Ce que reçoit la page n'a pas changé.
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            serde_json::json!({ "tours": 1, "entree": 140, "sortie": 10, "cache": 5000,
                "estimes": 0, "cout": 0, "sansCout": 1, "dureeMs": 30_000 })
        );
    }

    #[test]
    fn the_average_turn_of_each_model_leaves_out_what_was_not_measured() {
        let (_dir, _store, c) = conso();
        assert_eq!(c.moyennes().unwrap(), []);
        let t = |entree, cache_ecrit, modele| Tour {
            entree,
            cache_ecrit,
            ..tour("p", "a", modele, None)
        };
        c.ajouter(&t(100, 40, "x"), LE).unwrap();
        // Un autre projet compte aussi, et la moyenne s'arrondit.
        let autre = Tour {
            projet: "q".into(),
            sortie: 13,
            cache: 6000,
            ..t(201, 60, "x")
        };
        c.ajouter(&autre, LE).unwrap();
        let estime = Tour {
            estime: true,
            ..t(9_000, 0, "x")
        };
        c.ajouter(&estime, LE).unwrap();
        c.ajouter(&t(7, 0, "a"), LE).unwrap();
        let ailleurs = Tour {
            harness: "codex".into(),
            ..t(8, 0, "a")
        };
        c.ajouter(&ailleurs, LE).unwrap();
        let m = |harness: &str, modele: &str, tours, entree| Moyenne {
            harness: harness.into(),
            modele: modele.into(),
            tours,
            entree,
            sortie: 10,
            cache: 5000,
            cache_ecrit: 0,
        };
        assert_eq!(
            c.moyennes().unwrap(),
            [
                m("claude", "a", 1, 7),
                Moyenne {
                    sortie: 12,
                    cache: 5500,
                    cache_ecrit: 50,
                    ..m("claude", "x", 2, 151)
                },
                m("codex", "a", 1, 8),
            ]
        );
    }

    /// Une base d'avant la colonne `cache_ecrit`, avec un tour.
    fn ancienne_base(dir: &std::path::Path) {
        let conn = Connection::open(dir.join(FICHIER)).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE tours (
                 le INTEGER NOT NULL, projet TEXT NOT NULL, projet_nom TEXT NOT NULL,
                 agent TEXT NOT NULL, agent_nom TEXT NOT NULL, harness TEXT NOT NULL,
                 modele TEXT NOT NULL, entree INTEGER NOT NULL, sortie INTEGER NOT NULL,
                 cache INTEGER NOT NULL, estime INTEGER NOT NULL, cout INTEGER,
                 duree_ms INTEGER NOT NULL
             );
             INSERT INTO tours VALUES (1, 'p', 'P', 'a', 'A', 'claude', 'x', 100, 10, 5000, 0, 7, 9);",
        )
        .unwrap();
    }

    #[test]
    fn an_older_database_keeps_its_turns() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        ancienne_base(dir.path());
        let c = store.conso().unwrap();
        let ancien = Somme {
            tours: 1,
            entree: 100,
            sortie: 10,
            cache: 5000,
            cout: 7,
            duree_ms: 9,
            ..Somme::default()
        };
        assert_eq!(c.somme(Portee::Application, None).unwrap(), ancien);
        // Ses écritures de cache sont mêlées à l'entrée : il ne se mesure pas.
        assert_eq!(c.moyennes().unwrap(), []);
        c.ajouter(&tour("p", "a", "x", None), LE).unwrap();
        // Rouverte, elle ne se convertit pas deux fois.
        let c = store.conso().unwrap();
        assert_eq!(c.somme(Portee::Application, None).unwrap().entree, 200);
        assert_eq!(c.moyennes().unwrap()[0].tours, 1);
    }

    #[test]
    fn two_connections_convert_the_same_database_at_once() {
        for _ in 0..10 {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(dir.path()).unwrap();
            ancienne_base(dir.path());
            let depart = std::sync::Barrier::new(4);
            std::thread::scope(|s| {
                for _ in 0..4 {
                    s.spawn(|| {
                        depart.wait();
                        let c = store.conso().unwrap();
                        c.ajouter(&tour("p", "a", "x", None), LE).unwrap();
                    });
                }
            });
            let c = store.conso().unwrap();
            assert_eq!(c.somme(Portee::Application, None).unwrap().tours, 5);
        }
    }

    #[test]
    fn a_conversion_done_meanwhile_is_not_done_again() {
        let dir = tempfile::tempdir().unwrap();
        ancienne_base(dir.path());
        let mut conn = Connection::open(dir.path().join(FICHIER)).unwrap();
        convertir(&mut conn).unwrap();
        convertir(&mut conn).unwrap();
        assert!(a_cache_ecrit(&conn).unwrap());
    }

    #[test]
    fn lines_group_by_agent_and_model_the_dearest_first() {
        let (_dir, _store, c) = conso();
        c.ajouter(&tour("p", "a", "x", None), LE).unwrap();
        c.ajouter(&tour("p", "a", "y", Some(3)), LE).unwrap();
        c.ajouter(&tour("p", "b", "x", Some(9)), LE).unwrap();
        c.ajouter(
            &Tour {
                agent_nom: "Renommé".into(),
                ..tour("p", "a", "x", None)
            },
            LE,
        )
        .unwrap();
        c.ajouter(&tour("q", "c", "x", Some(1)), LE).unwrap();
        let vues = |p| {
            c.lignes(p, None)
                .unwrap()
                .into_iter()
                .map(|l| (l.agent_nom, l.modele, l.somme.tours, l.somme.cout))
                .collect::<Vec<_>>()
        };
        let l = |a: &str, m: &str, t, c| (a.to_string(), m.to_string(), t, c);
        assert_eq!(
            vues(Portee::Projet("p")),
            [
                l("Agent b", "x", 1, 9),
                l("Renommé", "y", 1, 3),
                l("Renommé", "x", 2, 0)
            ]
        );
        assert_eq!(vues(Portee::Application).len(), 4);
        assert_eq!(c.lignes(Portee::Application, Some(LE)).unwrap(), vec![]);
        let l = &c.lignes(Portee::Projet("q"), None).unwrap()[0];
        assert_eq!(
            (l.projet.as_str(), l.projet_nom.as_str(), l.harness.as_str()),
            ("q", "Projet q", "claude")
        );
    }

    #[test]
    fn a_budget_counts_its_period_or_since_it_was_restarted() {
        let (_dir, _store, c) = conso();
        let jours = time::Duration::days;
        for (n, cout) in [(40, 1), (20, 10), (3, 100), (0, 1000)] {
            c.ajouter(
                &tour("p", "a", "x", Some(cout)),
                LE - jours(n) - jours(1) / 2,
            )
            .unwrap();
        }
        let p = Portee::Projet("p");
        let compte = |period| {
            let b = Budget {
                period,
                ..Budget::default()
            };
            c.du_budget(p, &b, LE).unwrap().cout
        };
        assert_eq!(compte(Periode::Total), 1111);
        assert_eq!(compte(Periode::Month), 1110);
        assert_eq!(compte(Periode::Week), 1100);
        assert_eq!(compte(Periode::Day), 1000);
        assert_eq!(c.relance(p).unwrap(), None);
        c.relancer(p, LE - jours(1)).unwrap();
        assert_eq!(c.relance(p).unwrap(), Some(LE - jours(1)));
        assert_eq!(compte(Periode::Total), 1000);
        assert_eq!(compte(Periode::Day), 1000);
        c.relancer(p, LE).unwrap();
        assert_eq!(compte(Periode::Day), 0);
        c.suspendre_economie("p", "a", LE).unwrap();
        assert_eq!(c.economie_suspendue("p", "a").unwrap(), Some(LE));
        assert_eq!(c.economie_suspendue("p", "b").unwrap(), None);
        // Chacun le sien.
        assert_eq!(c.relance(Portee::Application).unwrap(), None);
        assert_eq!(c.relance(Portee::Agent("p", "a")).unwrap(), None);
    }

    #[test]
    fn a_ceiling_is_reached_when_it_is_touched() {
        let s = Somme {
            entree: 900,
            sortie: 100,
            cache: 99_999,
            cout: 50_000,
            duree_ms: 179_999,
            ..Somme::default()
        };
        let b = |cents, tokens, minutes| Budget {
            cents,
            tokens,
            minutes,
            period: Periode::Total,
        };
        assert_eq!(b(None, None, None).atteint(&s), None);
        assert_eq!(b(Some(6), Some(1001), Some(3)).atteint(&s), None);
        assert_eq!(
            b(Some(5), Some(1), Some(1)).atteint(&s),
            Some(Plafond::Cout(50_000, 5))
        );
        assert_eq!(
            b(None, Some(1000), Some(1)).atteint(&s),
            Some(Plafond::Jetons(1000, 1000))
        );
        assert_eq!(
            b(None, None, Some(2)).atteint(&s),
            Some(Plafond::Duree(2, 2))
        );
        assert!(Budget::default().est_vide());
        for x in [
            b(Some(1), None, None),
            b(None, Some(1), None),
            b(None, None, Some(1)),
        ] {
            assert!(!x.est_vide() && x.valider().is_ok());
        }
        assert!(b(Some(0), None, None).valider().is_err());
        assert!(b(None, None, Some(1_000_000_000_001)).valider().is_err());
    }

    #[test]
    fn the_settings_are_checked_at_each_level() {
        let mut s = Settings::default();
        assert_eq!(
            (s.cost_alert, s.economy_at, s.economy_resume),
            (100, 0, false)
        );
        assert!(s.budget.est_vide() && validate(&s).is_ok());
        let projet = Overrides {
            economy_at: Some(80),
            economy_resume: Some(true),
            ..Overrides::default()
        };
        let e = s.effective(&projet, None);
        assert_eq!((e.economy_at, e.economy_resume), (80, true));
        let zero = Budget {
            cents: Some(0),
            ..Budget::default()
        };
        s.budget = zero;
        assert!(validate(&s).is_err());
        s = Settings {
            cost_alert: 100_000_001,
            ..Settings::default()
        };
        assert!(validate(&s).is_err());
        s = Settings {
            economy_at: 101,
            ..Settings::default()
        };
        assert!(validate(&s).is_err());
        let refuse = |o: Overrides| crate::heritage::validate_overrides(&o, true).is_err();
        assert!(refuse(Overrides {
            budget: Some(zero),
            ..Overrides::default()
        }));
        assert!(refuse(Overrides {
            economy_at: Some(101),
            ..Overrides::default()
        }));
        assert!(!refuse(projet));
    }

    #[test]
    fn a_budget_is_short_on_disk() {
        let lu: Budget = serde_json::from_str(r#"{"cents":500}"#).unwrap();
        assert_eq!((lu.cents, lu.period), (Some(500), Periode::Month));
        assert_eq!(
            serde_json::to_string(&lu).unwrap(),
            r#"{"cents":500,"period":"month"}"#
        );
    }

    #[test]
    fn the_last_limits_of_each_harness_are_kept() {
        let (_dir, store, c) = conso();
        c.garder_limites("codex", "[1]", LE).unwrap();
        c.garder_limites("claude", "[2]", LE).unwrap();
        c.garder_limites("codex", "[3]", LE + time::Duration::hours(1))
            .unwrap();
        assert_eq!(
            store.conso().unwrap().limites().unwrap(),
            [
                ("claude".to_string(), LE, "[2]".to_string()),
                (
                    "codex".to_string(),
                    LE + time::Duration::hours(1),
                    "[3]".to_string()
                )
            ]
        );
    }
}
