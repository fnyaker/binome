//! Attendre le calme : une action ne part qu'après un délai sans nouvel
//! événement. Chaque événement réarme le minuteur de sa clé ; un texte en
//! cours de frappe ne déclenche donc rien. Sert aux observations et au
//! compteur des changements en attente (voir `docs/notifier.md`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::task::JoinHandle;

/// Pour chaque clé en attente : son numéro d'armement et sa tâche.
type Armed = Arc<Mutex<HashMap<String, (u64, JoinHandle<()>)>>>;

/// Des minuteurs, un par clé.
#[derive(Default)]
pub struct Calme {
    armed: Armed,
    next: Mutex<u64>,
}

impl Calme {
    /// Lance `action` dans `delay`, sauf si la clé est réarmée d'ici là : le
    /// minuteur précédent de la clé est alors annulé. Sans moteur tokio (un
    /// appel hors du serveur), rien n'est armé.
    pub fn rearm(&self, key: &str, delay: Duration, action: impl FnOnce() + Send + 'static) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let generation = {
            let mut next = self.next.lock().unwrap();
            *next += 1;
            *next
        };
        // L'échéance part de l'appel, pas du premier tour de la tâche.
        let deadline = tokio::time::Instant::now() + delay;
        let armed = Arc::clone(&self.armed);
        let owned = key.to_string();
        let mut map = self.armed.lock().unwrap();
        let task = runtime.spawn(async move {
            tokio::time::sleep_until(deadline).await;
            {
                let mut map = armed.lock().unwrap();
                // Réarmé entre-temps : ce minuteur n'est plus le bon.
                if map.get(&owned).is_none_or(|(g, _)| *g != generation) {
                    return;
                }
                map.remove(&owned);
            }
            action();
        });
        if let Some((_, old)) = map.insert(key.to_string(), (generation, task)) {
            old.abort();
        }
    }

    /// Annule le minuteur d'une clé, s'il y en a un.
    pub fn cancel(&self, key: &str) {
        if let Some((_, task)) = self.armed.lock().unwrap().remove(key) {
            task.abort();
        }
    }

    /// La clé attend-elle le calme ?
    #[cfg(test)]
    pub fn is_armed(&self, key: &str) -> bool {
        self.armed.lock().unwrap().contains_key(key)
    }
}

impl Drop for Calme {
    fn drop(&mut self) {
        for (_, (_, task)) in self.armed.lock().unwrap().drain() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn counter() -> (Arc<AtomicUsize>, impl Fn() -> Box<dyn FnOnce() + Send>) {
        let n = Arc::new(AtomicUsize::new(0));
        let m = Arc::clone(&n);
        (n, move || {
            let m = Arc::clone(&m);
            Box::new(move || {
                m.fetch_add(1, Ordering::SeqCst);
            })
        })
    }

    /// Laisse tourner les tâches prêtes, l'horloge arrêtée.
    async fn settle() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[tokio::test(start_paused = true)]
    async fn the_action_waits_for_a_whole_delay_without_event() {
        let calme = Calme::default();
        let (fired, action) = counter();
        calme.rearm("n1", SECOND, action());
        assert!(calme.is_armed("n1"));
        tokio::time::advance(Duration::from_millis(600)).await;
        settle().await;
        // Une frappe : tout recommence.
        calme.rearm("n1", SECOND, action());
        tokio::time::advance(Duration::from_millis(600)).await;
        settle().await;
        assert_eq!(fired.load(Ordering::SeqCst), 0);
        tokio::time::advance(Duration::from_millis(399)).await;
        settle().await;
        assert_eq!(
            fired.load(Ordering::SeqCst),
            0,
            "pas avant la seconde pleine"
        );
        tokio::time::advance(Duration::from_millis(1)).await;
        settle().await;
        assert_eq!(fired.load(Ordering::SeqCst), 1, "une seule fois");
        assert!(!calme.is_armed("n1"));
        tokio::time::advance(SECOND * 5).await;
        settle().await;
        assert_eq!(fired.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn each_key_has_its_own_timer_and_can_be_cancelled() {
        let calme = Calme::default();
        let (fired, action) = counter();
        calme.rearm("a", SECOND, action());
        calme.rearm("b", SECOND * 2, action());
        calme.rearm("c", SECOND, action());
        calme.cancel("c");
        calme.cancel("absente");
        assert!(!calme.is_armed("c"));
        tokio::time::advance(SECOND).await;
        settle().await;
        assert_eq!(fired.load(Ordering::SeqCst), 1);
        assert!(calme.is_armed("b"));
        tokio::time::advance(SECOND).await;
        settle().await;
        assert_eq!(fired.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn an_action_may_rearm_its_own_key() {
        let calme = Arc::new(Calme::default());
        let (fired, action) = counter();
        let again = Arc::clone(&calme);
        let first = action();
        let second = action();
        calme.rearm("a", SECOND, move || {
            first();
            again.rearm("a", SECOND, second);
        });
        tokio::time::advance(SECOND).await;
        settle().await;
        assert!(calme.is_armed("a"));
        tokio::time::advance(SECOND).await;
        settle().await;
        assert_eq!(fired.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn dropping_the_timers_cancels_them() {
        let (fired, action) = counter();
        let calme = Calme::default();
        calme.rearm("a", SECOND, action());
        drop(calme);
        tokio::time::advance(SECOND * 2).await;
        settle().await;
        assert_eq!(fired.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn without_a_runtime_nothing_is_armed() {
        let calme = Calme::default();
        calme.rearm("a", SECOND, || panic!("jamais"));
        assert!(!calme.is_armed("a"));
    }
}
