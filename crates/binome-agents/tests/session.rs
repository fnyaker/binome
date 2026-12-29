//! Sessions ACP contre le vrai binaire `binome-faux-harness`, et contre de
//! petits harness en shell pour les cas que le faux harness ne produit pas.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use binome_agents::session::{Compaction, CompactionStatus};
use binome_agents::{
    AcpCommand, Block, Depense, Event, PermissionRequest, Session, SessionConfig, SessionError,
    StopReason,
};
use binome_core::protocol::{
    Activity, HarnessCommand, PermissionKind, PlanEntry, PlanStatus, ToolStatus,
};
use tokio::sync::mpsc;

fn faux(args: &[&str]) -> AcpCommand {
    AcpCommand {
        program: env!("CARGO_BIN_EXE_binome-faux-harness").into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: vec![],
    }
}

fn config(command: AcpCommand) -> SessionConfig {
    SessionConfig {
        command,
        cwd: std::env::temp_dir(),
        agent_cwd: None,
        cleanup: None,
        model: None,
        effort: None,
        options: Default::default(),
        mcp_servers: vec![],
        timeout: Duration::from_secs(5),
    }
}

async fn start(args: &[&str]) -> Session {
    Session::start(config(faux(args))).await.unwrap()
}

/// Échéance de chaque attente : un mutant qui bloque la session doit faire
/// échouer le test vite, pas l'arrêter au délai global de cargo-mutants.
async fn within<T>(fut: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), fut)
        .await
        .expect("délai dépassé")
}

/// Un tour complet : tous les événements, dans l'ordre, puis la raison de fin.
async fn turn(session: &Session, text: &str) -> (Result<StopReason, SessionError>, Vec<Event>) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let result = within(session.prompt(&[text.to_string()], tx)).await;
    let mut events = Vec::new();
    while let Some(e) = within(rx.recv()).await {
        events.push(e);
    }
    (result, events)
}

fn text_of(events: &[Event]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

fn tool(id: &str, title: &str, status: ToolStatus) -> Event {
    Event::Activity(Activity::tool(id, title, status))
}

/// L'outil de lecture du faux harness.
fn reading(status: ToolStatus) -> Event {
    Event::Activity(Activity::Tool {
        id: "t1".into(),
        title: "Lecture du canevas".into(),
        status,
        category: Some("read".into()),
        detail: None,
        at: 0,
        files: vec![],
    })
}

fn same(a: &Event, b: &Event) -> bool {
    match (a, b) {
        (Event::Text(x), Event::Text(y)) | (Event::Thought(x), Event::Thought(y)) => x == y,
        (Event::Activity(x), Event::Activity(y)) => x == y,
        _ => false,
    }
}

fn script(dir: &Path, name: &str, body: &str) -> AcpCommand {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    // Le shell lit le fichier : lancé lui-même, il serait « occupé » si un autre
    // essai lance un programme pendant qu'on l'écrit.
    AcpCommand {
        program: "/bin/sh".into(),
        args: vec![path.to_str().unwrap().into()],
        env: vec![],
    }
}

const INIT: &str = r#"read l; echo '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}'
"#;
const NEW: &str = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s"}}'
"#;
/// Lit le prompt et mémorise son numéro dans `$id`.
const READ_PROMPT: &str = r#"read l; id=$(echo "$l" | sed 's/.*"id":\([0-9]*\).*/\1/')
"#;
const END: &str = r#"echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"stopReason\":\"end_turn\"}}"
sleep 30
"#;

/// Un harness en shell qui, pendant le premier prompt, dit `lines`.
fn scripted(dir: &Path, lines: &[&str]) -> AcpCommand {
    let say: String = lines.iter().map(|l| format!("echo '{l}'\n")).collect();
    script(
        dir,
        "scripte",
        &format!("{INIT}{NEW}{READ_PROMPT}{say}{END}"),
    )
}

fn update(body: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{body}}}}}"#
    )
}

#[tokio::test]
async fn a_turn_streams_thought_tool_and_text() {
    let session = start(&["acp"]).await;
    assert!(session.is_alive());
    let (result, events) = turn(&session, "bonjour").await;
    assert_eq!(result.unwrap(), StopReason::EndTurn);
    let want = [
        Event::Thought("Je réfléchis.".into()),
        reading(ToolStatus::Pending),
        reading(ToolStatus::Completed),
        Event::Text("Reçu : ".into()),
        Event::Text("bonjour".into()),
        Event::Text(" [modèle rapide]".into()),
    ];
    assert_eq!(events.len(), want.len(), "{events:?}");
    for (got, want) in events.iter().zip(&want) {
        assert!(same(got, want), "{got:?} != {want:?}");
    }
}

#[tokio::test]
async fn consecutive_turns_share_the_session() {
    let session = start(&[]).await;
    let (_, first) = turn(&session, "un").await;
    let (result, second) = turn(&session, "deux").await;
    assert_eq!(result.unwrap(), StopReason::EndTurn);
    assert_eq!(text_of(&first), "Reçu : un [modèle rapide]");
    assert_eq!(text_of(&second), "Reçu : deux [modèle rapide]");
}

#[tokio::test]
async fn the_prompt_has_one_block_per_message_and_the_last_one_counts() {
    let session = start(&[]).await;
    let (tx, mut rx) = mpsc::unbounded_channel();
    let blocks = vec![
        "Consigne".to_string(),
        "[fil] Humain : un".to_string(),
        "[fil] Autre : deux".to_string(),
    ];
    within(session.prompt(&blocks, tx)).await.unwrap();
    let mut events = Vec::new();
    while let Some(e) = rx.recv().await {
        events.push(e);
    }
    assert_eq!(text_of(&events), "Reçu : deux [modèle rapide]");
}

#[tokio::test]
async fn a_harness_says_whether_it_reads_images_and_receives_them_in_order() {
    // Rien d'annoncé : pas d'image.
    let sans = start(&[]).await;
    assert!(!sans.accepts_images());
    let session = start(&["--images"]).await;
    assert!(session.accepts_images());
    let image = |mime: &str| Block::Image {
        mime: mime.into(),
        data: "aW1hZ2U=".into(),
    };
    let blocks = [
        Block::Text("[fil] Humain : un".into()),
        image("image/png"),
        Block::Text("[fil] Humain : deux".into()),
        image("image/jpeg"),
    ];
    let (tx, mut rx) = mpsc::unbounded_channel();
    within(session.prompt_blocks(&blocks, tx)).await.unwrap();
    let mut events = Vec::new();
    while let Some(e) = within(rx.recv()).await {
        events.push(e);
    }
    assert_eq!(
        text_of(&events),
        "Reçu : deux [modèle rapide] Images : image/png (8), image/jpeg (8)"
    );
    // Un harness sans vision refuse le tour : Binome ne doit rien lui envoyer.
    let (tx, _rx) = mpsc::unbounded_channel();
    let refus = within(sans.prompt_blocks(&blocks, tx)).await;
    assert!(
        matches!(refus, Err(SessionError::Rejected(ref m)) if m.contains("image")),
        "{refus:?}"
    );
}

#[tokio::test]
async fn the_event_channel_is_closed_when_the_turn_ends() {
    let session = start(&[]).await;
    let (tx, mut rx) = mpsc::unbounded_channel();
    within(session.prompt(&["x".to_string()], tx))
        .await
        .unwrap();
    while rx.try_recv().is_ok() {}
    assert!(
        tokio::time::timeout(Duration::from_secs(1), rx.recv())
            .await
            .expect("le canal doit être fermé")
            .is_none()
    );
}

#[tokio::test]
async fn the_chosen_model_and_effort_are_applied() {
    let mut cfg = config(faux(&[]));
    cfg.model = Some("fort".into());
    cfg.effort = Some("haut".into());
    let session = Session::start(cfg).await.unwrap();
    let (_, events) = turn(&session, "salut").await;
    assert_eq!(text_of(&events), "Reçu : salut [modèle fort]");
}

#[tokio::test]
async fn the_model_alone_is_applied_and_unknown_choices_do_not_break() {
    let mut cfg = config(faux(&[]));
    cfg.effort = Some("inconnu".into());
    let session = Session::start(cfg).await.unwrap();
    let (_, events) = turn(&session, "a").await;
    assert_eq!(text_of(&events), "Reçu : a [modèle rapide]");

    // Un modèle déjà actif n'est pas redemandé : la valeur reste celle-là.
    let mut cfg = config(faux(&[]));
    cfg.model = Some("rapide".into());
    let session = Session::start(cfg).await.unwrap();
    let (_, events) = turn(&session, "b").await;
    assert_eq!(text_of(&events), "Reçu : b [modèle rapide]");
}

#[tokio::test]
async fn the_session_starts_in_the_given_directory() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = script(
        dir.path(),
        "cwd",
        &format!(
            "pwd > {}/cwd.txt\n{INIT}{NEW}{READ_PROMPT}{END}",
            dir.path().display()
        ),
    );
    let mut cfg = config(cmd);
    cfg.cwd = dir.path().to_path_buf();
    let _session = Session::start(cfg).await.unwrap();
    let seen = std::fs::read_to_string(dir.path().join("cwd.txt")).unwrap();
    assert_eq!(Path::new(seen.trim()), dir.path().canonicalize().unwrap());
}

/// Lance un tour dans une tâche ; renvoie les événements au fil de l'eau.
fn spawn_turn(
    session: &Arc<Session>,
    text: &str,
) -> (
    tokio::task::JoinHandle<Result<StopReason, SessionError>>,
    mpsc::UnboundedReceiver<Event>,
) {
    let (tx, rx) = mpsc::unbounded_channel();
    let session = Arc::clone(session);
    let text = text.to_string();
    let handle = tokio::spawn(async move { session.prompt(&[text], tx).await });
    (handle, rx)
}

async fn next_event(rx: &mut mpsc::UnboundedReceiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("événement attendu")
        .expect("canal fermé")
}

async fn permission(rx: &mut mpsc::UnboundedReceiver<Event>) -> PermissionRequest {
    loop {
        if let Event::Permission(p) = next_event(rx).await {
            return p;
        }
    }
}

async fn finish(
    handle: tokio::task::JoinHandle<Result<StopReason, SessionError>>,
    mut rx: mpsc::UnboundedReceiver<Event>,
) -> (StopReason, String) {
    let result = tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .expect("le tour doit finir")
        .unwrap()
        .unwrap();
    let mut events = Vec::new();
    while let Some(e) = rx.recv().await {
        events.push(e);
    }
    (result, text_of(&events))
}

#[tokio::test]
async fn permission_allowed_by_the_user() {
    let session = Arc::new(start(&[]).await);
    let (handle, mut rx) = spawn_turn(&session, "demande une permission");
    let request = permission(&mut rx).await;
    assert_eq!(request.title, "Écrire un fichier");
    assert_eq!(request.options.len(), 2);
    assert_eq!(request.options[0].option_id, "autoriser");
    assert_eq!(request.options[0].name, "Autoriser");
    assert_eq!(request.options[0].kind, PermissionKind::AllowOnce);
    assert_eq!(request.options[1].option_id, "refuser");
    assert_eq!(request.options[1].kind, PermissionKind::RejectOnce);
    request.reply.send(Some("autoriser".into())).unwrap();
    let (stop, text) = finish(handle, rx).await;
    assert_eq!(stop, StopReason::EndTurn);
    assert_eq!(text, "Autorisé");
}

#[tokio::test]
async fn permission_refused_or_dismissed() {
    for reply in [Some("refuser".to_string()), None] {
        let session = Arc::new(start(&[]).await);
        let (handle, mut rx) = spawn_turn(&session, "permission svp");
        let request = permission(&mut rx).await;
        request.reply.send(reply).unwrap();
        let (stop, text) = finish(handle, rx).await;
        assert_eq!(stop, StopReason::EndTurn);
        assert_eq!(text, "Refusé");
    }
}

#[tokio::test]
async fn dropping_the_permission_request_refuses_it() {
    let session = Arc::new(start(&[]).await);
    let (handle, mut rx) = spawn_turn(&session, "permission");
    drop(permission(&mut rx).await);
    let (_, text) = finish(handle, rx).await;
    assert_eq!(text, "Refusé");
}

#[tokio::test]
async fn cancel_stops_a_slow_turn() {
    let session = Arc::new(start(&[]).await);
    let (handle, mut rx) = spawn_turn(&session, "sois lent");
    assert!(matches!(next_event(&mut rx).await, Event::Text(t) if t == "."));
    let started = std::time::Instant::now();
    session.cancel().await;
    let (stop, _) = finish(handle, rx).await;
    assert_eq!(stop, StopReason::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn cancel_answers_pending_permissions() {
    let session = Arc::new(start(&[]).await);
    let (handle, mut rx) = spawn_turn(&session, "permission");
    let request = permission(&mut rx).await;
    session.cancel().await;
    let (stop, text) = finish(handle, rx).await;
    assert_eq!(stop, StopReason::Cancelled);
    assert_eq!(text, "", "annulé : pas de réponse");
    assert!(request.reply.is_closed(), "la demande n'attend plus rien");
}

#[tokio::test]
async fn a_cancelled_turn_leaves_the_session_usable() {
    let session = Arc::new(start(&[]).await);
    let (handle, mut rx) = spawn_turn(&session, "lent");
    next_event(&mut rx).await;
    session.cancel().await;
    finish(handle, rx).await;
    let (result, events) = turn(&session, "encore").await;
    assert_eq!(result.unwrap(), StopReason::EndTurn);
    assert_eq!(text_of(&events), "Reçu : encore [modèle rapide]");
}

#[tokio::test]
async fn the_relay_instruction_is_echoed_with_the_target() {
    let session = start(&[]).await;
    let (_, events) = turn(&session, "[fil] Humain : relaie à @Critique, merci").await;
    assert_eq!(text_of(&events), "Je transmets à @Critique.");
}

#[tokio::test]
async fn authentication_errors_are_reported_as_such() {
    let err = Session::start(config(faux(&["--needs-auth"])))
        .await
        .err()
        .unwrap();
    assert!(
        matches!(&err, SessionError::NeedsAuth(m) if m.contains("authentification")),
        "{err:?}"
    );
    assert!(err.to_string().contains("authentification"));
}

#[tokio::test]
async fn a_login_lost_during_a_turn_is_reported_as_such() {
    let session = Session::start(config(faux(&[]))).await.unwrap();
    let (tx, _events) = tokio::sync::mpsc::unbounded_channel();
    let err = session
        .prompt(&["connexion-perdue".into()], tx)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, SessionError::NeedsAuth(m) if m == "jeton refusé"),
        "{err:?}"
    );
}

fn new_error(code: i64, message: &str) -> String {
    format!(
        r#"read l; echo '{{"jsonrpc":"2.0","id":0,"result":{{"protocolVersion":1}}}}'
read l; echo '{{"jsonrpc":"2.0","id":1,"error":{{"code":{code},"message":"{message}"}}}}'
sleep 30
"#
    )
}

#[tokio::test]
async fn the_code_or_the_word_auth_means_needs_auth() {
    let dir = tempfile::tempdir().unwrap();
    for (code, message, auth) in [
        (-32000, "connexion nécessaire", true),
        (-1, "Please AUTHenticate", true),
        (-32603, "disque plein", false),
        (-32001, "disque plein", false),
    ] {
        let cmd = script(dir.path(), "erreur", &new_error(code, message));
        let err = Session::start(config(cmd)).await.err().unwrap();
        match (auth, &err) {
            (true, SessionError::NeedsAuth(m)) | (false, SessionError::Rejected(m)) => {
                assert_eq!(m, message)
            }
            _ => panic!("{code} {message} : {err:?}"),
        }
    }
}

#[tokio::test]
async fn a_refused_initialize_is_a_rejection() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = script(
        dir.path(),
        "refuse",
        r#"read l; echo '{"jsonrpc":"2.0","id":0,"error":{"code":-32600,"message":"version non prise en charge"}}'
sleep 30
"#,
    );
    let err = Session::start(config(cmd)).await.err().unwrap();
    assert!(
        matches!(&err, SessionError::Rejected(m) if m.contains("version")),
        "{err:?}"
    );
    assert!(err.to_string().contains("version"));
}

#[tokio::test]
async fn startup_failures_are_explained() {
    let dir = tempfile::tempdir().unwrap();
    let missing = AcpCommand {
        program: dir.path().join("absent"),
        args: vec![],
        env: vec![],
    };
    let err = Session::start(config(missing)).await.err().unwrap();
    assert!(matches!(err, SessionError::Spawn(_)));
    assert!(err.to_string().contains("lancer"));

    let crashed = script(dir.path(), "plante", "echo 'boom' >&2\nexit 3\n");
    let err = Session::start(config(crashed)).await.err().unwrap();
    assert!(
        matches!(&err, SessionError::Exited(m) if m.contains("boom")),
        "{err:?}"
    );
    assert!(err.to_string().contains("boom"));

    let silent = script(dir.path(), "muet", "sleep 30\n");
    let mut cfg = config(silent);
    cfg.timeout = Duration::from_millis(300);
    let started = std::time::Instant::now();
    let err = Session::start(cfg).await.err().unwrap();
    assert!(matches!(err, SessionError::Timeout(0)), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    let mut cfg = config(script(dir.path(), "muet2", "sleep 30\n"));
    cfg.timeout = Duration::from_millis(1100);
    let err = Session::start(cfg).await.err().unwrap();
    assert!(matches!(err, SessionError::Timeout(1)), "{err:?}");
    assert!(err.to_string().contains("1 secondes"));
}

#[tokio::test]
async fn a_harness_that_dies_during_a_turn_is_reported() {
    let session = start(&["--crash"]).await;
    assert!(session.is_alive());
    let (result, _) = turn(&session, "bonjour").await;
    assert!(matches!(result, Err(SessionError::Exited(_))), "{result:?}");
    assert!(!session.is_alive());
    // Plus rien à écrire : l'erreur est immédiate, sans attendre.
    let (again, _) = turn(&session, "encore").await;
    assert!(matches!(again, Err(SessionError::Exited(_))), "{again:?}");
}

#[tokio::test]
async fn the_last_stderr_lines_explain_a_death() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = script(
        dir.path(),
        "meurt",
        &format!("{INIT}{NEW}read l\necho 'plus de mémoire' >&2\nexit 1\n"),
    );
    let session = Session::start(config(cmd)).await.unwrap();
    let (result, _) = turn(&session, "x").await;
    let Err(SessionError::Exited(detail)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(detail, " (plus de mémoire)");

    // Un harness sans message d'erreur : pas de détail.
    let cmd = script(
        dir.path(),
        "meurt2",
        &format!("{INIT}{NEW}read l\nexit 1\n"),
    );
    let session = Session::start(config(cmd)).await.unwrap();
    let (result, _) = turn(&session, "x").await;
    let Err(SessionError::Exited(detail)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(detail, "");
}

#[tokio::test]
async fn only_the_last_five_stderr_lines_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = script(
        dir.path(),
        "bavard",
        &format!(
            "{INIT}{NEW}read l\nfor i in 1 2 3 4 5 6 7; do echo \"ligne $i\" >&2; done\nexit 1\n"
        ),
    );
    let session = Session::start(config(cmd)).await.unwrap();
    let (result, _) = turn(&session, "x").await;
    let Err(SessionError::Exited(detail)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(detail, " (ligne 3 / ligne 4 / ligne 5 / ligne 6 / ligne 7)");
}

#[tokio::test]
async fn other_requests_get_method_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let body = [
        INIT,
        NEW,
        READ_PROMPT,
        r#"echo '{"jsonrpc":"2.0","id":77,"method":"fs/read_text_file","params":{}}'
read r
case "$r" in
  *-32601*'"id":77'*|*'"id":77'*-32601*) say=reponse-ok;;
  *) say=reponse-mauvaise;;
esac
echo '{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"'$say'"}}}}'
"#,
        END,
    ]
    .concat();
    let session = Session::start(config(script(dir.path(), "curieux", &body)))
        .await
        .unwrap();
    let (result, events) = turn(&session, "x").await;
    assert_eq!(result.unwrap(), StopReason::EndTurn);
    assert_eq!(text_of(&events), "reponse-ok");
}

#[tokio::test]
async fn tool_updates_are_merged_and_unknown_updates_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let lines = [
        "pas du json",
        r#"{"jsonrpc":"2.0","method":"bruit"}"#,
        &update(r#"{"sessionUpdate":"usage_update"}"#),
        &update(r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"image","data":"x"}}"#),
        &update(
            r#"{"sessionUpdate":"tool_call","toolCallId":"a","title":"Écrire","status":"in_progress"}"#,
        ),
        &update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"a","status":"failed"}"#),
        &update(
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"a","title":"Écrire (raté)","status":"bizarre"}"#,
        ),
        &update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"b"}"#),
        &update(
            r#"{"sessionUpdate":"tool_call","toolCallId":"c","title":"Lire","status":"in_progress"}"#,
        ),
        &update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c","status":"pending"}"#),
        &update(r#"{"sessionUpdate":"tool_call","title":"sans identifiant"}"#),
        &update(
            r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"fini"}}"#,
        ),
        &update(
            r#"{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"hum"}}"#,
        ),
        &update(r#"{"sessionUpdate":"agent_thought_chunk"}"#),
    ];
    let cmd = scripted(dir.path(), &lines);
    let session = Session::start(config(cmd)).await.unwrap();
    let (result, events) = turn(&session, "x").await;
    assert_eq!(result.unwrap(), StopReason::EndTurn);
    let want = [
        tool("a", "Écrire", ToolStatus::InProgress),
        tool("a", "Écrire", ToolStatus::Failed),
        tool("a", "Écrire (raté)", ToolStatus::Failed),
        tool("b", "Outil", ToolStatus::Pending),
        tool("c", "Lire", ToolStatus::InProgress),
        tool("c", "Lire", ToolStatus::Pending),
        Event::Text("fini".into()),
        Event::Thought("hum".into()),
    ];
    assert_eq!(events.len(), want.len(), "{events:?}");
    for (got, want) in events.iter().zip(&want) {
        assert!(same(got, want), "{got:?} != {want:?}");
    }
}

#[tokio::test]
async fn the_four_tool_statuses_are_understood() {
    let dir = tempfile::tempdir().unwrap();
    let lines: Vec<String> = ["pending", "in_progress", "completed", "failed"]
        .iter()
        .map(|s| {
            update(&format!(
                r#"{{"sessionUpdate":"tool_call","toolCallId":"{s}","title":"t","status":"{s}"}}"#
            ))
        })
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let session = Session::start(config(scripted(dir.path(), &refs)))
        .await
        .unwrap();
    let (_, events) = turn(&session, "x").await;
    let got: Vec<ToolStatus> = events
        .iter()
        .filter_map(|e| match e {
            Event::Activity(Activity::Tool { status, .. }) => Some(*status),
            _ => None,
        })
        .collect();
    assert_eq!(
        got,
        [
            ToolStatus::Pending,
            ToolStatus::InProgress,
            ToolStatus::Completed,
            ToolStatus::Failed
        ]
    );
}

/// Le dernier état de l'outil après les notifications `lines`.
async fn last_tool(lines: &[String]) -> Activity {
    let dir = tempfile::tempdir().unwrap();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let session = Session::start(config(scripted(dir.path(), &refs)))
        .await
        .unwrap();
    let (_, events) = turn(&session, "x").await;
    match events.into_iter().last() {
        Some(Event::Activity(activity)) => activity,
        other => panic!("{other:?}"),
    }
}

fn detail_of(activity: &Activity) -> Option<&str> {
    match activity {
        Activity::Tool { detail, .. } => detail.as_deref(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_tool_keeps_its_category_and_shows_its_latest_content() {
    let start = update(
        r#"{"sessionUpdate":"tool_call","toolCallId":"a","title":"cargo test","kind":"execute","content":[{"type":"content","content":{"type":"text","text":"Lance les tests"}}]}"#,
    );
    // Sans contenu, ou avec un contenu vide, le détail connu reste.
    let running = update(
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"a","status":"in_progress","content":[]}"#,
    );
    let activity = last_tool(&[start.clone(), running]).await;
    assert_eq!(
        activity,
        Activity::Tool {
            id: "a".into(),
            title: "cargo test".into(),
            status: ToolStatus::InProgress,
            category: Some("execute".into()),
            detail: Some("Lance les tests".into()),
            at: 0,
            files: vec![],
        }
    );
    // Le résultat le remplace, sans les clôtures Markdown ; un terminal est ignoré.
    let done = update(
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed","content":[{"type":"terminal","terminalId":"z"},{"type":"content","content":{"type":"text","text":"```console\u000a12 passed\u000a```"}},{"type":"content","content":{"type":"text","text":"fin"}}]}"#,
    );
    assert_eq!(
        detail_of(&last_tool(&[start, done]).await),
        Some("12 passed\nfin")
    );
}

#[tokio::test]
async fn a_tool_gathers_every_file_it_cites() {
    let start = update(
        r#"{"sessionUpdate":"tool_call","toolCallId":"a","title":"Edit","locations":[{"path":"/projet/a.rs","line":3},{"path":""},{"line":1}]}"#,
    );
    let next = update(
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"a","locations":[{"path":"/projet/b.rs"}],"content":[{"type":"content","path":"non"},{"type":"diff","path":"/projet/a.rs","newText":"x"},{"type":"diff","path":"/projet/c.rs","newText":"x"}]}"#,
    );
    let files = |a: Activity| match a {
        Activity::Tool { files, .. } => files,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        files(last_tool(std::slice::from_ref(&start)).await),
        ["/projet/a.rs"]
    );
    assert_eq!(
        files(last_tool(&[start, next]).await),
        ["/projet/a.rs", "/projet/b.rs", "/projet/c.rs"]
    );
    // Un outil qui parcourt tout ne remplit pas le journal.
    let many: Vec<String> = (0..150).map(|i| format!(r#"{{"path":"f{i}"}}"#)).collect();
    let wide = update(&format!(
        r#"{{"sessionUpdate":"tool_call","toolCallId":"a","title":"Grep","locations":[{}]}}"#,
        many.join(",")
    ));
    assert_eq!(files(last_tool(&[wide]).await).len(), 100);
}

#[tokio::test]
async fn a_file_change_shows_only_the_changed_lines() {
    let change = |old: &str, new: &str| {
        update(&format!(
            r#"{{"sessionUpdate":"tool_call","toolCallId":"a","title":"Edit","content":[{{"type":"diff","path":"src/a.rs","oldText":{old},"newText":{new}}}]}}"#
        ))
    };
    let edit = change(
        r#""un\u000adeux\u000atrois\u000aquatre""#,
        r#""un\u000aDEUX\u000abis\u000atrois\u000aquatre""#,
    );
    assert_eq!(
        detail_of(&last_tool(&[edit]).await),
        Some("src/a.rs\n- deux\n+ DEUX\n+ bis")
    );
    // Un fichier neuf, puis une ligne répétée ajoutée : rien n'est compté deux fois.
    assert_eq!(
        detail_of(&last_tool(&[change("null", r#""a\u000ab""#)]).await),
        Some("src/a.rs\n+ a\n+ b")
    );
    assert_eq!(
        detail_of(&last_tool(&[change(r#""a""#, r#""a\u000aa""#)]).await),
        Some("src/a.rs\n+ a")
    );
}

#[tokio::test]
async fn plans_become_activities() {
    let dir = tempfile::tempdir().unwrap();
    let plan = update(
        r#"{"sessionUpdate":"plan","entries":[{"content":"Lire","priority":"high","status":"completed"},{"content":"Écrire","priority":"low","status":"in_progress"},{"content":"Relire","priority":"low","status":"pending"},{"content":"Autre","status":"inconnu"},{"priority":"low"}]}"#,
    );
    let sans_entrees = update(r#"{"sessionUpdate":"plan"}"#);
    let session = Session::start(config(scripted(dir.path(), &[&plan, &sans_entrees])))
        .await
        .unwrap();
    let (_, events) = turn(&session, "x").await;
    assert_eq!(
        events.len(),
        1,
        "un plan sans entrées est ignoré : {events:?}"
    );
    let Event::Activity(activity) = &events[0] else {
        panic!("{events:?}")
    };
    let entry = |c: &str, s| PlanEntry {
        content: c.into(),
        status: s,
    };
    assert_eq!(
        *activity,
        Activity::plan(vec![
            entry("Lire", PlanStatus::Completed),
            entry("Écrire", PlanStatus::InProgress),
            entry("Relire", PlanStatus::Pending),
            entry("Autre", PlanStatus::Pending),
            entry("", PlanStatus::Pending),
        ])
    );
}

#[tokio::test]
async fn other_stop_reasons_are_passed_through() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = script(
        dir.path(),
        "limite",
        &format!(
            r#"{INIT}{NEW}{READ_PROMPT}echo "{{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{{\"stopReason\":\"max_tokens\"}}}}"
sleep 30
"#
        ),
    );
    let session = Session::start(config(cmd)).await.unwrap();
    let (result, _) = turn(&session, "x").await;
    assert_eq!(result.unwrap(), StopReason::Other("max_tokens".into()));
}

#[tokio::test]
async fn a_rejected_prompt_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = script(
        dir.path(),
        "refuse-prompt",
        &format!(
            r#"{INIT}{NEW}{READ_PROMPT}echo "{{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{{\"code\":-32603,\"message\":\"quota dépassé\"}}}}"
sleep 30
"#
        ),
    );
    let session = Session::start(config(cmd)).await.unwrap();
    let (result, _) = turn(&session, "x").await;
    assert!(
        matches!(&result, Err(SessionError::Rejected(m)) if m == "quota dépassé"),
        "{result:?}"
    );
    assert!(session.is_alive());
}

#[tokio::test]
async fn a_permission_outside_a_turn_is_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    // Le harness demande une autorisation sans prompt en cours, puis relaie la réponse.
    let cmd = script(
        dir.path(),
        "seul",
        &format!(
            r#"{INIT}{NEW}echo '{{"jsonrpc":"2.0","id":55,"method":"session/request_permission","params":{{"toolCall":{{"title":"x"}},"options":[]}}}}'
read r
case "$r" in *cancelled*) echo ok > {d}/reponse.txt;; *) echo "$r" > {d}/reponse.txt;; esac
sleep 30
"#,
            d = dir.path().display()
        ),
    );
    let _session = Session::start(config(cmd)).await.unwrap();
    for _ in 0..50 {
        // Le shell crée le fichier avant d'y écrire : un fichier vide n'est
        // pas encore la réponse.
        if let Ok(r) = std::fs::read_to_string(dir.path().join("reponse.txt"))
            && !r.is_empty()
        {
            assert_eq!(r.trim(), "ok");
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("le harness n'a pas reçu de réponse");
}

#[tokio::test]
async fn a_permission_names_its_tool_apart_from_its_title() {
    for (call, name) in [
        (
            r#"{"title":"T","name":"mcp__binome__ecrire"}"#,
            Some("mcp__binome__ecrire"),
        ),
        (
            r#"{"title":"T","_meta":{"claudeCode":{"toolName":"Bash"}}}"#,
            Some("Bash"),
        ),
        (r#"{"title":"mcp__binome__ecrire"}"#, None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":55,"method":"session/request_permission","params":{{"toolCall":{call},"options":[]}}}}"#
        );
        let cmd = script(
            dir.path(),
            "nomme",
            &format!("{INIT}{NEW}{READ_PROMPT}echo '{request}'\nread r\n{END}"),
        );
        let session = Arc::new(Session::start(config(cmd)).await.unwrap());
        let (_handle, mut rx) = spawn_turn(&session, "x");
        assert_eq!(permission(&mut rx).await.tool.as_deref(), name, "{call}");
    }
}

#[tokio::test]
async fn a_permission_gives_the_command_it_would_run() {
    let annonce = |outil: &str| {
        update(&format!(
            r#"{{"sessionUpdate":"tool_call","toolCallId":"a",{outil}}}"#
        ))
    };
    let bash = annonce(r#""title":"Terminal","kind":"execute","rawInput":{"command":"rm a"}"#);
    let lit = annonce(r#""title":"Read a","kind":"read""#);
    for (avant, call, command) in [
        (
            None,
            r#"{"rawInput":{"command":"git push"}}"#,
            Some("git push"),
        ),
        (
            None,
            r#"{"rawInput":{"cmd":["git","push"]}}"#,
            Some("git push"),
        ),
        // Un titre seul, d'un outil qui lance des programmes ou inconnu.
        (
            None,
            r#"{"title":"`ls -l`","kind":"execute"}"#,
            Some("`ls -l`"),
        ),
        (None, r#"{"title":"ls"}"#, Some("ls")),
        (None, r#"{"title":"Edit rm","kind":"edit"}"#, None),
        (
            None,
            r#"{"title":"x","kind":"edit","rawInput":{"command":3}}"#,
            None,
        ),
        (
            None,
            r#"{"title":"x","kind":"edit","rawInput":{"command":[]}}"#,
            None,
        ),
        (None, r#"{}"#, None),
        // L'outil annoncé avant la demande a dit la commande.
        (
            Some(&bash),
            r#"{"toolCallId":"a","title":"Terminal"}"#,
            Some("rm a"),
        ),
        (
            Some(&bash),
            r#"{"toolCallId":"b","title":"ls"}"#,
            Some("ls"),
        ),
        (Some(&lit), r#"{"toolCallId":"a"}"#, None),
    ] {
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":55,"method":"session/request_permission","params":{{"toolCall":{call},"options":[]}}}}"#
        );
        let avant = avant
            .map(|a: &String| format!("echo '{a}'\n"))
            .unwrap_or_default();
        let dir = tempfile::tempdir().unwrap();
        let cmd = script(
            dir.path(),
            "commande",
            &format!("{INIT}{NEW}{READ_PROMPT}{avant}echo '{request}'\nread r\n{END}"),
        );
        let session = Arc::new(Session::start(config(cmd)).await.unwrap());
        let (_handle, mut rx) = spawn_turn(&session, "x");
        assert_eq!(
            permission(&mut rx).await.command.as_deref(),
            command,
            "{call}"
        );
    }
}

#[tokio::test]
async fn permission_options_with_unknown_kinds_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let request = r#"{"jsonrpc":"2.0","id":55,"method":"session/request_permission","params":{"toolCall":{},"options":[{"optionId":"a","name":"A","kind":"allow_always"},{"optionId":"b","name":"B","kind":"bizarre"},{"name":"sans id","kind":"allow_once"},{"optionId":"c","kind":"reject_always"}]}}"#;
    let cmd = script(
        dir.path(),
        "options",
        &format!("{INIT}{NEW}{READ_PROMPT}echo '{request}'\nread r\n{END}"),
    );
    let session = Arc::new(Session::start(config(cmd)).await.unwrap());
    let (handle, mut rx) = spawn_turn(&session, "x");
    let request = permission(&mut rx).await;
    assert_eq!(request.title, "Autorisation demandée");
    assert_eq!(request.tool, None);
    let got: Vec<_> = request
        .options
        .iter()
        .map(|o| (o.option_id.as_str(), o.name.as_str(), o.kind))
        .collect();
    assert_eq!(
        got,
        [
            ("a", "A", PermissionKind::AllowAlways),
            ("c", "", PermissionKind::RejectAlways)
        ]
    );
    request.reply.send(None).unwrap();
    finish(handle, rx).await;
}

#[tokio::test]
async fn dropping_the_session_stops_the_process() {
    let session = start(&[]).await;
    let pid = session.pid().expect("identifiant du processus");
    let proc = format!("/proc/{pid}");
    assert!(Path::new(&proc).exists());
    drop(session);
    for _ in 0..100 {
        if !Path::new(&proc).exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("le processus du harness tourne encore");
}

/// Un serveur MCP en shell : il note chaque ligne reçue dans `mcp.log` et
/// répond à `initialize` et à `tools/call` (jamais aux notifications).
fn fake_mcp(dir: &Path) -> serde_json::Value {
    let path = dir.join("serveur-mcp");
    let log = dir.join("mcp.log");
    std::fs::write(
        &path,
        format!(
            r#"#!/bin/sh
while read l; do
  echo "$l" >> {log}
  id=$(echo "$l" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$l" in
    *'"method":"initialize"'*) echo '{{"jsonrpc":"2.0","id":'$id',"result":{{"protocolVersion":"2025-06-18","capabilities":{{"tools":{{}}}},"serverInfo":{{"name":"faux","version":"1"}}}}}}' ;;
    *'"method":"tools/call"'*) echo '{{"jsonrpc":"2.0","id":'$id',"result":{{"content":[{{"type":"text","text":"résultat factice"}}],"isError":false}}}}' ;;
  esac
done
"#,
            log = log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    serde_json::json!({ "name": "binome", "command": path, "args": ["mcp", "--x"], "env": [] })
}

fn mcp_log(dir: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(dir.join("mcp.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[tokio::test]
async fn session_new_receives_the_mcp_servers() {
    let dir = tempfile::tempdir().unwrap();
    let cmd = script(
        dir.path(),
        "capture",
        &format!(
            r#"{INIT}read l; echo "$l" > {}/new.json; echo '{{"jsonrpc":"2.0","id":1,"result":{{"sessionId":"s"}}}}'
{READ_PROMPT}{END}"#,
            dir.path().display()
        ),
    );
    // Sans serveur : liste vide.
    let _ = Session::start(config(cmd.clone())).await.unwrap();
    let new: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("new.json")).unwrap())
            .unwrap();
    assert_eq!(new["method"], "session/new");
    assert_eq!(new["params"]["mcpServers"], serde_json::json!([]));

    // Avec un serveur : transmis tel quel.
    let server = serde_json::json!({
        "name": "binome", "command": "/chemin/binome",
        "args": ["mcp", "--url", "http://127.0.0.1:1/x", "--token", "t"], "env": []
    });
    let mut cfg = config(cmd);
    cfg.mcp_servers = vec![server.clone()];
    let _ = Session::start(cfg).await.unwrap();
    let new: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("new.json")).unwrap())
            .unwrap();
    assert_eq!(new["params"]["mcpServers"], serde_json::json!([server]));
}

#[tokio::test]
async fn a_server_the_harness_cannot_reach_is_not_sent() {
    let web = |kind: &str| serde_json::json!({ "type": kind, "name": kind, "url": "http://h/", "headers": [] });
    let servers = vec![web("http"), web("sse")];
    let refused = |s: &Session| -> Vec<String> {
        s.mcp_refused()
            .iter()
            .map(|(name, transport)| format!("{name}:{transport}"))
            .collect()
    };
    for (args, expected) in [
        (&[][..], &["http:http", "sse:sse"][..]),
        (&["--mcp-http"], &["sse:sse"]),
    ] {
        let mut cfg = config(faux(args));
        cfg.mcp_servers = servers.clone();
        let session = Session::start(cfg).await.unwrap();
        assert_eq!(refused(&session), expected);
    }
    assert!(start(&[]).await.mcp_refused().is_empty());
}

async fn mcp_session(dir: &Path) -> Session {
    let mut cfg = config(faux(&[]));
    cfg.mcp_servers = vec![fake_mcp(dir)];
    Session::start(cfg).await.unwrap()
}

#[tokio::test]
async fn the_faux_harness_starts_the_mcp_server_it_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let _session = mcp_session(dir.path()).await;
    // Ses deux premiers messages : initialize, puis la notification.
    let mut log = Vec::new();
    for _ in 0..100 {
        log = mcp_log(dir.path());
        if log.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!(log[0]["method"], "initialize");
    assert_eq!(log[0]["params"]["protocolVersion"], "2025-06-18");
    assert!(log[0]["id"].is_number());
    assert_eq!(log[1]["method"], "notifications/initialized");
    assert!(log[1].get("id").is_none());
}

#[tokio::test]
async fn the_faux_harness_calls_the_mcp_tools_on_request() {
    let dir = tempfile::tempdir().unwrap();
    let session = mcp_session(dir.path()).await;
    let cases = [
        (
            "[fil] Maître : outil:ecrire fil bonjour tout le monde",
            "ecrire",
            serde_json::json!({ "fil": "fil", "texte": "bonjour tout le monde" }),
        ),
        (
            "[#Canal] Maître : outil:ouvrir Critique,Rédacteur Un message",
            "ouvrir_fil",
            serde_json::json!({ "agents": ["Critique", "Rédacteur"], "mission": "Un message" }),
        ),
        (
            "[fil] Maître : outil:lire abc123",
            "lire_fil",
            serde_json::json!({ "fil": "abc123" }),
        ),
        (
            "[fil] Maître : outil:agents",
            "lister_agents",
            serde_json::json!({}),
        ),
    ];
    for (prompt, tool, arguments) in cases {
        let (result, events) = turn(&session, prompt).await;
        assert_eq!(result.unwrap(), StopReason::EndTurn);
        assert_eq!(text_of(&events), "Outil : résultat factice", "{prompt}");
        let call = mcp_log(dir.path()).pop().unwrap();
        assert_eq!(call["method"], "tools/call", "{prompt}");
        assert_eq!(call["params"]["name"], tool, "{prompt}");
        assert_eq!(call["params"]["arguments"], arguments, "{prompt}");
    }
}

#[tokio::test]
async fn a_tool_request_without_mcp_server_or_with_bad_arguments_is_said_so() {
    let session = start(&[]).await;
    let (_, events) = turn(&session, "[fil] Maître : outil:agents").await;
    assert_eq!(text_of(&events), "Outil : aucun serveur MCP");

    let dir = tempfile::tempdir().unwrap();
    let session = mcp_session(dir.path()).await;
    // Un outil inconnu ou incomplet n'appelle rien : on répond comme d'habitude.
    let (_, events) = turn(&session, "[fil] Maître : outil:ecrire fil").await;
    assert_eq!(text_of(&events), "Reçu : outil:ecrire fil [modèle rapide]");
    let (_, events) = turn(&session, "[fil] Maître : outil:inconnu x").await;
    assert_eq!(text_of(&events), "Reçu : outil:inconnu x [modèle rapide]");
    let calls = mcp_log(dir.path())
        .iter()
        .filter(|m| m["method"] == "tools/call")
        .count();
    assert_eq!(calls, 0);
}

#[tokio::test]
async fn the_faux_harness_counts_the_attached_context() {
    let session = start(&[]).await;
    let prompt = "[fil] Maître : une question\n\nContexte joint :\n- note « A » (n1) :\ntexte\n- canvas « B » (c1) :\nautre\n- document « C » (d1) :\nencore";
    let (_, events) = turn(&session, prompt).await;
    assert_eq!(
        text_of(&events),
        "Reçu : une question [modèle rapide] Contexte : 3 élément(s)"
    );
}

#[tokio::test]
async fn the_environment_reaches_the_harness() {
    let dir = tempfile::tempdir().unwrap();
    // Le harness ne répond à `session/new` que si la variable est transmise.
    let mut command = script(
        dir.path(),
        "env",
        &format!("{INIT}if [ \"$BINOME_TEST_VAR\" = ok ]; then\n{NEW}else\nexit 1\nfi\nsleep 30\n"),
    );
    command.env = vec![("BINOME_TEST_VAR".into(), "ok".into())];
    let session = Session::start(config(command))
        .await
        .expect("variable transmise");
    assert!(session.is_alive());
}

/// Un harness en shell qui note le `session/new` reçu dans `new.json`.
fn capture_new(dir: &Path) -> AcpCommand {
    script(
        dir,
        "capture",
        &format!(
            r#"{INIT}read l; echo "$l" > {}/new.json; echo '{{"jsonrpc":"2.0","id":1,"result":{{"sessionId":"s"}}}}'
{READ_PROMPT}{END}"#,
            dir.display()
        ),
    )
}

fn new_params(dir: &Path) -> serde_json::Value {
    let new: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("new.json")).unwrap()).unwrap();
    new["params"].clone()
}

#[tokio::test]
async fn session_new_gets_the_directory_the_harness_sees() {
    let dir = tempfile::tempdir().unwrap();
    // Sans dossier particulier : celui du processus.
    let mut cfg = config(capture_new(dir.path()));
    cfg.cwd = dir.path().to_path_buf();
    let _session = Session::start(cfg.clone()).await.unwrap();
    assert_eq!(new_params(dir.path())["cwd"], dir.path().to_str().unwrap());

    // Dans un conteneur, le harness voit `/projet`, pas le dossier du PC.
    cfg.agent_cwd = Some("/projet".into());
    let _session = Session::start(cfg).await.unwrap();
    assert_eq!(new_params(dir.path())["cwd"], "/projet");
}

#[tokio::test]
async fn dropping_the_session_runs_its_cleanup_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut cleanup = script(
        dir.path(),
        "nettoyage",
        &format!(
            "echo \"$@ $NETTOYAGE\" > {}/nettoye.txt\n",
            dir.path().display()
        ),
    );
    let mut cfg = config(faux(&[]));
    cleanup
        .args
        .extend(["rm", "-f", "conteneur"].map(Into::into));
    cleanup.env = vec![("NETTOYAGE".into(), "oui".into())];
    cfg.cleanup = Some(cleanup);
    let session = Session::start(cfg).await.unwrap();
    let done = dir.path().join("nettoye.txt");
    assert!(!done.exists(), "rien tant que la session vit");
    drop(session);
    for _ in 0..100 {
        if let Ok(text) = std::fs::read_to_string(&done)
            && text.ends_with('\n')
        {
            assert_eq!(text, "rm -f conteneur oui\n");
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("la commande de nettoyage n'a pas tourné");
}

#[tokio::test]
async fn a_session_that_fails_to_open_is_cleaned_up_too() {
    let dir = tempfile::tempdir().unwrap();
    let cleanup = script(
        dir.path(),
        "nettoyage",
        &format!("touch {}/nettoye\n", dir.path().display()),
    );
    let mut cfg = config(script(dir.path(), "muet", "sleep 30\n"));
    cfg.timeout = Duration::from_millis(300);
    cfg.cleanup = Some(cleanup);
    assert!(matches!(
        Session::start(cfg).await,
        Err(SessionError::Timeout(_))
    ));
    for _ in 0..100 {
        if dir.path().join("nettoye").exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("la commande de nettoyage n'a pas tourné");
}

// ---- Contexte (docs/contexte.md) -------------------------------------------

fn usage_of(events: &[Event]) -> Vec<(u64, u64)> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Usage(u) => Some((u.used, u.size)),
            _ => None,
        })
        .collect()
}

fn compactions_of(events: &[Event]) -> Vec<Compaction> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Compaction(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn usage_updates_become_events() {
    let dir = tempfile::tempdir().unwrap();
    let lines = [
        &update(r#"{"sessionUpdate":"usage_update","used":1200,"size":200000}"#),
        // Incomplets : ignorés.
        &update(r#"{"sessionUpdate":"usage_update","used":5}"#),
        &update(r#"{"sessionUpdate":"usage_update","size":5}"#),
        &update(
            r#"{"sessionUpdate":"usage_update","used":1500,"size":200000,"cost":{"amount":0.5,"currency":"USD"}}"#,
        ),
    ];
    let session = Session::start(config(scripted(dir.path(), &lines.map(|l| l.as_str()))))
        .await
        .unwrap();
    let (result, events) = turn(&session, "x").await;
    assert_eq!(result.unwrap(), StopReason::EndTurn);
    assert_eq!(usage_of(&events), [(1200, 200_000), (1500, 200_000)]);
    assert_eq!(events.len(), 2, "{events:?}");
}

#[tokio::test]
async fn a_session_tells_what_it_spent_and_what_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let body = [
        update(r#"{"sessionUpdate":"usage_update","used":5,"size":9,"cost":{"amount":0.5,"currency":"USD"}}"#),
        r#"{"jsonrpc":"2.0","method":"quota/status_update","params":{"pools":[{"poolId":"plan","meters":[{"meterId":"five_hour","usedPercent":40}]}]}}"#.into(),
        r#"{"jsonrpc":"2.0","method":"quota/status_update","params":{}}"#.into(),
    ]
    .map(|l| format!("echo '{l}'\n"))
    .concat();
    let end = r#"echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"stopReason\":\"end_turn\",\"usage\":{\"totalTokens\":30,\"inputTokens\":10,\"outputTokens\":20}}}"
sleep 30
"#;
    let session = Session::start(config(script(
        dir.path(),
        "depense",
        &format!("{INIT}{NEW}{READ_PROMPT}{body}{end}"),
    )))
    .await
    .unwrap();
    assert_eq!(session.prendre_depense(), Depense::default());
    turn(&session, "x").await.0.unwrap();
    let d = session.prendre_depense();
    assert_eq!(d.cout, Some(500_000));
    assert_eq!(
        d.jetons.map(|j| (j.entree, j.sortie, j.cache)),
        Some((10, 20, 0))
    );
    assert_eq!(session.prendre_depense(), Depense::default());
    let limites = session.prendre_limites().unwrap();
    assert_eq!(limites[0].id, "plan/five_hour");
    assert_eq!(limites[0].utilise, Some(40.0));
    assert_eq!(session.prendre_limites(), None);
}

#[tokio::test]
async fn compaction_updates_carry_their_summary() {
    let dir = tempfile::tempdir().unwrap();
    let lines = [
        &update(
            r#"{"sessionUpdate":"compaction_update","compactionId":"c1","status":"in_progress"}"#,
        ),
        &update(
            r#"{"sessionUpdate":"compaction_summary_chunk","compactionId":"c1","content":{"type":"text","text":"Résumé "}}"#,
        ),
        &update(
            r#"{"sessionUpdate":"compaction_summary_chunk","compactionId":"c1","content":{"type":"text","text":"fini"}}"#,
        ),
        &update(
            r#"{"sessionUpdate":"compaction_update","compactionId":"c1","status":"completed"}"#,
        ),
        // `summary: null` efface le résumé retenu.
        &update(
            r#"{"sessionUpdate":"compaction_update","compactionId":"c1","status":"completed","summary":null}"#,
        ),
        // Un résumé complet remplace ce qui a été reçu.
        &update(
            r#"{"sessionUpdate":"compaction_update","compactionId":"c2","status":"completed","summary":[{"type":"text","text":"Tout"},{"type":"image","data":"x"},{"type":"text","text":" ici"}]}"#,
        ),
        &update(
            r#"{"sessionUpdate":"compaction_update","compactionId":"c3","status":"failed","error":"trop gros"}"#,
        ),
        &update(
            r#"{"sessionUpdate":"compaction_update","compactionId":"c4","status":"cancelled"}"#,
        ),
        &update(r#"{"sessionUpdate":"compaction_update","compactionId":"c5","status":"_maison"}"#),
        // Sans identifiant, ou morceau sans texte : ignorés.
        &update(r#"{"sessionUpdate":"compaction_update","status":"completed"}"#),
        &update(r#"{"sessionUpdate":"compaction_summary_chunk","compactionId":"c1"}"#),
        &update(
            r#"{"sessionUpdate":"compaction_summary_chunk","content":{"type":"text","text":"x"}}"#,
        ),
    ];
    let session = Session::start(config(scripted(dir.path(), &lines.map(|l| l.as_str()))))
        .await
        .unwrap();
    let (_, events) = turn(&session, "x").await;
    let c = |id: &str, status: CompactionStatus, summary: Option<&str>, error: Option<&str>| {
        Compaction {
            id: id.into(),
            status,
            summary: summary.map(String::from),
            error: error.map(String::from),
        }
    };
    assert_eq!(
        compactions_of(&events),
        [
            c("c1", CompactionStatus::InProgress, None, None),
            c("c1", CompactionStatus::Completed, Some("Résumé fini"), None),
            c("c1", CompactionStatus::Completed, None, None),
            c("c2", CompactionStatus::Completed, Some("Tout ici"), None),
            c("c3", CompactionStatus::Failed, None, Some("trop gros")),
            c("c4", CompactionStatus::Cancelled, None, None),
            c("c5", CompactionStatus::Other("_maison".into()), None, None),
        ]
    );
    assert_eq!(events.len(), 7, "{events:?}");
}

/// Un harness en shell qui note l'`initialize` reçu dans `init.json` et
/// annonce des commandes juste après `session/new`, puis d'autres pendant le
/// premier tour.
fn capture_init(dir: &Path) -> AcpCommand {
    let before = update(
        r#"{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"compact","description":"Compacte","input":null},{"name":"web","description":"Cherche","input":{"hint":"requête"}},{"description":"sans nom"}]}"#,
    );
    let during = update(
        r#"{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"init","description":"Initialise"}]}"#,
    );
    script(
        dir,
        "init",
        &format!(
            r#"read l; echo "$l" > {}/init.json; echo '{{"jsonrpc":"2.0","id":0,"result":{{"protocolVersion":1}}}}'
{NEW}echo '{before}'
{READ_PROMPT}echo '{during}'
{END}"#,
            dir.display()
        ),
    )
}

#[tokio::test]
async fn initialize_announces_the_compaction_capability() {
    let dir = tempfile::tempdir().unwrap();
    let _session = Session::start(config(capture_init(dir.path())))
        .await
        .unwrap();
    let init: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("init.json")).unwrap())
            .unwrap();
    assert_eq!(
        init["params"]["clientCapabilities"]["session"]["compaction"],
        serde_json::json!({})
    );
}

async fn wait_commands(session: &Session, n: usize) -> Vec<HarnessCommand> {
    for _ in 0..100 {
        let commands = session.commands();
        if commands.len() == n {
            return commands;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("commandes : {:?}", session.commands());
}

#[tokio::test]
async fn announced_commands_are_kept_even_outside_a_turn() {
    let dir = tempfile::tempdir().unwrap();
    let session = Session::start(config(capture_init(dir.path())))
        .await
        .unwrap();
    let commands = wait_commands(&session, 2).await;
    assert_eq!(
        commands,
        [
            HarnessCommand {
                name: "compact".into(),
                description: "Compacte".into(),
                hint: None
            },
            HarnessCommand {
                name: "web".into(),
                description: "Cherche".into(),
                hint: Some("requête".into())
            },
        ]
    );
    assert!(session.has_command("compact"));
    assert!(!session.has_command("init"));
    // Une nouvelle annonce remplace la liste.
    let (_, events) = turn(&session, "x").await;
    assert!(events.is_empty(), "{events:?}");
    assert_eq!(session.commands()[0].name, "init");
    assert_eq!(session.commands().len(), 1);
    assert!(session.has_command("init"));
}

#[tokio::test]
async fn the_session_knows_its_model() {
    // Le modèle du harness par défaut.
    assert_eq!(start(&[]).await.model().as_deref(), Some("rapide"));
    // Le modèle choisi.
    let mut cfg = config(faux(&[]));
    cfg.model = Some("fort".into());
    let session = Session::start(cfg).await.unwrap();
    assert_eq!(session.model().as_deref(), Some("fort"));
    // Un choix inconnu laisse celui du harness.
    let mut cfg = config(faux(&[]));
    cfg.model = Some("inconnu".into());
    let session = Session::start(cfg).await.unwrap();
    assert_eq!(session.model().as_deref(), Some("rapide"));
    // Un harness sans option de modèle n'en a pas.
    let dir = tempfile::tempdir().unwrap();
    let session = Session::start(config(scripted(dir.path(), &[])))
        .await
        .unwrap();
    assert_eq!(session.model(), None);
}

#[tokio::test]
async fn the_faux_harness_reports_usage_on_request() {
    let session = start(&[]).await;
    let (_, events) = turn(&session, "usage:1200/200000").await;
    assert_eq!(usage_of(&events), [(1200, 200_000)]);
    assert_eq!(text_of(&events), "Usage : 1200/200000");
}

#[tokio::test]
async fn the_faux_harness_announces_compact_unless_told_not_to() {
    let session = start(&[]).await;
    let commands = wait_commands(&session, 1).await;
    assert_eq!(commands[0].name, "compact");
    assert_eq!(commands[0].description, "Compacte le contexte");
    let session = start(&["--sans-compact"]).await;
    let (_, _) = turn(&session, "bonjour").await;
    assert!(session.commands().is_empty());
}

#[tokio::test]
async fn the_faux_harness_compacts_on_slash_compact() {
    let session = start(&[]).await;
    turn(&session, "usage:150000/180000").await.0.unwrap();
    let (result, events) = turn(&session, "/compact").await;
    assert_eq!(result.unwrap(), StopReason::EndTurn);
    let compactions = compactions_of(&events);
    assert_eq!(compactions.len(), 2, "{events:?}");
    assert_eq!(compactions[0].status, CompactionStatus::InProgress);
    assert_eq!(compactions[1].status, CompactionStatus::Completed);
    assert_eq!(
        compactions[1].summary.as_deref(),
        Some("Résumé du harness.")
    );
    assert_eq!(usage_of(&events), [(1000, 180_000)], "même taille qu'avant");
    assert_eq!(text_of(&events), "Contexte compacté.");
    // Sans taille annoncée : 200 000.
    let session = start(&[]).await;
    let (_, events) = turn(&session, "/compact").await;
    assert_eq!(usage_of(&events), [(1000, 200_000)]);
}

#[tokio::test]
async fn the_faux_harness_writes_a_handoff_summary() {
    let session = start(&[]).await;
    turn(&session, "[fil] Léa : écris le plan").await.0.unwrap();
    let (_, events) = turn(
        &session,
        "Binome va compacter ton contexte. Écris ton résumé de passation…",
    )
    .await;
    assert_eq!(
        text_of(&events),
        "Décisions : aucune. État : écris le plan. Fichiers : aucun. Suite : continuer."
    );
}

#[tokio::test]
async fn the_faux_harness_can_compact_on_its_own() {
    let session = start(&[]).await;
    let (_, events) = turn(&session, "compacte-seul").await;
    let compactions = compactions_of(&events);
    assert_eq!(compactions.len(), 2, "{events:?}");
    assert_eq!(
        compactions[1].summary.as_deref(),
        Some("Résumé du harness.")
    );
    assert!(text_of(&events).starts_with("Reçu : compacte-seul"));
}

/// Le mode que voit le harness.
async fn mode(session: &Session) -> String {
    text_of(&turn(session, "quel mode").await.1)
}

#[tokio::test]
async fn the_plan_mode_is_entered_and_left_for_the_usual_one() {
    for flag in ["--modes", "--anciens-modes"] {
        let mut c = config(faux(&[flag]));
        let choix = [("mode", "libre"), ("inconnue", "x"), ("model", "inconnu")];
        c.options = choix.map(|(k, v)| (k.into(), v.into())).into();
        let session = Session::start(c).await.unwrap();
        assert_eq!(mode(&session).await, "Mode : libre", "{flag}");
        assert!(within(session.planifier(true)).await);
        assert_eq!(mode(&session).await, "Mode : plan");
        assert!(within(session.planifier(false)).await);
        assert_eq!(mode(&session).await, "Mode : libre");
        // Le harness change de mode seul : on n'y touche pas, sauf pour
        // quitter le plan.
        turn(&session, "change-mode:demande").await.0.unwrap();
        assert!(within(session.planifier(false)).await);
        assert_eq!(mode(&session).await, "Mode : demande", "{flag}");
        turn(&session, "change-mode:plan").await.0.unwrap();
        assert!(within(session.planifier(false)).await);
        assert_eq!(mode(&session).await, "Mode : libre", "{flag}");
    }
}

#[tokio::test]
async fn a_harness_without_plan_mode_says_so() {
    let session = start(&[]).await;
    assert!(!within(session.planifier(true)).await);
    assert!(!within(session.planifier(false)).await);
    assert_eq!(session.model().as_deref(), Some("rapide"));
}

#[tokio::test]
async fn a_request_carries_its_category_and_its_plan() {
    let session = Arc::new(start(&["--modes"]).await);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let s = Arc::clone(&session);
    let tour = tokio::spawn(async move { s.prompt(&["genre:switch_mode".into()], tx).await });
    let p = permission(&mut rx).await;
    assert_eq!(p.category.as_deref(), Some("switch_mode"));
    assert_eq!(p.detail.as_deref(), Some("1. Lire\n2. Écrire"));
    p.reply.send(Some("refuser".into())).unwrap();
    assert_eq!(within(tour).await.unwrap().unwrap(), StopReason::Cancelled);
}

/// Ce harness ne répond plus après l'ouverture : demander une option de trop
/// ferait échouer la session.
#[tokio::test]
async fn nothing_is_asked_for_a_value_already_there_or_not_proposed() {
    const OUVERTE: &str = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s","configOptions":[{"id":"mode","type":"select","currentValue":"libre","options":[{"value":"libre","name":"Libre"}]}]}}'
sleep 30
"#;
    for voulu in ["libre", "inconnu"] {
        let dir = tempfile::tempdir().unwrap();
        let mut c = config(script(dir.path(), "muet", &format!("{INIT}{OUVERTE}")));
        c.options = [("mode".into(), voulu.into())].into();
        c.timeout = Duration::from_secs(2);
        assert!(Session::start(c).await.is_ok(), "{voulu}");
    }
}

#[tokio::test]
async fn an_update_without_options_changes_none() {
    const OUVERTE: &str = r#"read l; echo '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s","configOptions":[{"id":"m","type":"select","category":"model","currentValue":"fort","options":[]}]}}'
"#;
    let dir = tempfile::tempdir().unwrap();
    let vide = update(r#"{"sessionUpdate":"config_option_update"}"#);
    let corps = format!("{INIT}{OUVERTE}{READ_PROMPT}echo '{vide}'\n{END}");
    let session = Session::start(config(script(dir.path(), "vide", &corps)))
        .await
        .unwrap();
    turn(&session, "x").await.0.unwrap();
    assert_eq!(session.model().as_deref(), Some("fort"));
}
