use std::sync::Once;
use std::time::Duration;

/// Un essai bloqué échoue au lieu d'attendre toujours. À part du moteur
/// asynchrone, qu'une boucle sans fin occuperait tout entier.
pub fn surveiller(patience: Duration) {
    static UNE_FOIS: Once = Once::new();
    UNE_FOIS.call_once(|| {
        std::thread::spawn(move || {
            std::thread::sleep(patience);
            eprintln!("un essai est bloqué");
            std::process::exit(101);
        });
    });
}
