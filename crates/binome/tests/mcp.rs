//! La vraie commande `binome mcp`, celle que les harness lancent.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn the_mcp_command_answers_json_rpc_on_stdio() {
    // Un port réservé puis rendu : personne n'y répond.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/mcp", closed.local_addr().unwrap());
    drop(closed);
    let mut child = Command::new(env!("CARGO_BIN_EXE_binome"))
        .args(["mcp", "--url", &url, "--token", "jeton"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = br#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#;
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(request).unwrap();
    stdin.write_all(b"\n").unwrap();
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    // La sortie ne porte que la réponse, sans aucune ligne de journal.
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.contains(r#""id":7"#), "{text}");
    assert!(text.contains("-32603"), "{text}");
}
