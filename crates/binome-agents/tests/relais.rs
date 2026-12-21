//! Le relais du réseau filtré (`binome-relais.js`), lancé pour de vrai avec
//! Node : ignoré si `node` manque.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Stdio;

use binome_agents::container::RELAY;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;

fn node() -> Option<PathBuf> {
    std::env::var_os("PATH")?
        .to_str()?
        .split(':')
        .map(|d| Path::new(d).join("node"))
        .find(|p| p.exists())
}

/// Un port TCP libre sur 127.0.0.1.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Lance le relais avec `table` et le programme `program…`, rend son code de
/// sortie et sa sortie standard.
async fn run(dir: &Path, table: Option<&str>, program: &[&str]) -> (Option<i32>, String) {
    let script = dir.join("binome-relais.js");
    std::fs::write(&script, RELAY).unwrap();
    let mut command = tokio::process::Command::new(node().unwrap());
    command.arg(&script).args(program).stdout(Stdio::piped());
    if let Some(table) = table {
        command.env("BINOME_RELAIS", table);
    }
    let out = tokio::time::timeout(std::time::Duration::from_secs(20), command.output())
        .await
        .expect("le relais se termine")
        .unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[tokio::test]
async fn each_local_port_reaches_its_engine_socket_then_the_program_runs() {
    let Some(node) = node() else {
        eprintln!("node absent : test ignoré");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("p.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 64];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let mut reply = b"pong:".to_vec();
                reply.extend_from_slice(&buf[..n]);
                let _ = stream.write_all(&reply).await;
            });
        }
    });
    let port = free_port();
    let client = format!(
        "const s=require('net').connect({port},'127.0.0.1',()=>s.write('ping'));\
         s.on('data',d=>{{process.stdout.write(String(d));process.exit(3)}})"
    );
    let table = format!("{port}={},", socket.display());
    let (code, out) = run(
        dir.path(),
        Some(&table),
        &[node.to_str().unwrap(), "-e", &client],
    )
    .await;
    assert_eq!(out, "pong:ping");
    assert_eq!(code, Some(3), "le code de sortie du programme est rendu");
}

#[tokio::test]
async fn without_a_table_the_program_runs_directly_and_without_program_it_stops() {
    let Some(node) = node() else {
        eprintln!("node absent : test ignoré");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (code, out) = run(
        dir.path(),
        None,
        &[node.to_str().unwrap(), "-e", "process.stdout.write('seul')"],
    )
    .await;
    assert_eq!((code, out.as_str()), (Some(0), "seul"));
    assert_eq!(run(dir.path(), Some(""), &[]).await.0, Some(64));
    assert_eq!(
        run(dir.path(), None, &["/nulle/part/programme"]).await.0,
        Some(127)
    );
    // Un port déjà pris : le relais s'arrête plutôt que de lancer un harness
    // sans réseau.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let table = format!("{port}=/nulle/part.sock");
    assert_eq!(
        run(
            dir.path(),
            Some(&table),
            &[node.to_str().unwrap(), "-e", ""]
        )
        .await
        .0,
        Some(70)
    );
}
