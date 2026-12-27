//! Le pont MCP stdio, seul, pour les tests d'intégration : mêmes arguments que
//! `binome mcp --url … --token …`. Cargo construit ce binaire avec les tests
//! du crate ; sans lui, les tests devraient lancer `cargo build -p binome` en
//! pleine exécution, et la compilation affamerait les tests qui attendent.
//! La vraie commande est vérifiée par `crates/binome/tests/mcp.rs`.

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["texte-pdf"] {
        return binome_server::texte_pdf();
    }
    let [mcp, url_flag, url, token_flag, token] = args.as_slice() else {
        anyhow::bail!("usage : mcp --url <adresse> --token <jeton>");
    };
    anyhow::ensure!(
        [mcp.as_str(), url_flag, token_flag] == ["mcp", "--url", "--token"],
        "usage : mcp --url <adresse> --token <jeton>"
    );
    let input = tokio::io::BufReader::new(tokio::io::stdin());
    binome_server::mcp_bridge(input, tokio::io::stdout(), url, token).await
}
